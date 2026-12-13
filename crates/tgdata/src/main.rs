use std::collections::BTreeMap;
use std::io::Write;
use std::process::ExitCode;

use tgdata::{GameData, Id};
use tgi::Count;

const USAGE: &str = "\
usage:
  tgdata coverage <game dir>          how much of each top-level block kind the definitions read
  tgdata coverage <game dir> <kind>   each key of one kind, e.g. Thing, with how often it is read
  tgdata audio    <game dir> [filter] sounds, speech and music by id, with their files and any missing
  tgdata cues     <game dir> [filter] the audio object templates play, by what sets it off
  tgdata effects  <game dir> [filter] the visual effects object templates show, by what sets them off
  tgdata messages <game dir>          the kinds of message, then the game events and the lines they post
  tgdata resources <game dir>         the resources, with what each is for and what a shortfall of it costs, and the resource bar's cells
  tgdata campaigns <game dir>         the campaigns and their missions, in the order they're played
  tgdata world-war <game dir>         the World War II campaigns, their sides and what each starts with, then the map's territories
  tgdata factions <game dir>          each nation's factions, their computer players and their special operations as tooltips show them
  tgdata random-maps <game dir>       the random map setups, with their sizes, terrain brushes and sides
  tgdata profile  <game dir> <id>     a computer player profile and its moods, as the game reads them
  tgdata widgets  <game dir> [name]   the in-match interface's widgets, or one by name, as trees with their bounds on the screen
  tgdata menu     <game dir> <file>   a menu layout's widgets, e.g. UI/Menus/debriefing.tgi, the same way";

/// Prints the library's warnings, such as data blocks that don't read.
struct Stderr;

impl log::Log for Stderr {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!(
                "tgdata: {}: {}",
                record.level().as_str().to_lowercase(),
                record.args()
            );
        }
    }

    fn flush(&self) {}
}

fn main() -> ExitCode {
    if log::set_logger(&Stderr).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["coverage", dir] => coverage(dir, None),
        ["coverage", dir, kind] => coverage(dir, Some(kind)),
        ["audio", dir] => audio(dir, ""),
        ["audio", dir, filter] => audio(dir, filter),
        ["cues", dir] => cues(dir, ""),
        ["cues", dir, filter] => cues(dir, filter),
        ["effects", dir] => effects(dir, ""),
        ["effects", dir, filter] => effects(dir, filter),
        ["messages", dir] => messages(dir),
        ["campaigns", dir] => campaigns(dir),
        ["world-war", dir] => world_war(dir),
        ["factions", dir] => factions(dir),
        ["random-maps", dir] => random_maps(dir),
        ["profile", dir, id] => profile(dir, id),
        ["resources", dir] => resources(dir),
        ["widgets", dir] => widgets(dir, None, None),
        ["widgets", dir, name] => widgets(dir, Some(name), None),
        ["menu", dir, file] => widgets(dir, None, Some(file)),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e)
            if e.downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::BrokenPipe) =>
        {
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("tgdata: {e}");
            ExitCode::FAILURE
        }
    }
}

type Res = Result<(), Box<dyn std::error::Error>>;

/// `println!` that returns an error instead of panicking when stdout is closed
/// (e.g. piped into `head`).
macro_rules! outln {
    ($($arg:tt)*) => {
        writeln!(std::io::stdout(), $($arg)*)?
    };
}

fn resources(dir: &str) -> Res {
    let game = GameData::open(dir.as_ref())?;
    for r in game.resources().iter() {
        let mut line = format!("{} ({:?}) {}", r.id, r.role, r.name);
        if let Some(by) = &r.limited_by {
            line += &format!(", limited by {by}");
        }
        let cost: Vec<String> = (r.purchase_cost.nonzero())
            .map(|(id, a)| format!("{a} {id}"))
            .collect();
        if !cost.is_empty() {
            line += &format!(", bought at {}", cost.join(" + "));
        }
        if let Some(glyph) = &r.glyph {
            line += &format!(", drawn as {glyph}");
        }
        outln!("{line}");
    }
    let bar: Vec<String> = game.economy_bar().iter().map(|id| id.to_string()).collect();
    outln!("resource bar: {}", bar.join(", "));
    Ok(())
}

fn widgets(dir: &str, name: Option<&str>, menu: Option<&str>) -> Res {
    use tgdata::widgets::{Rect, ViewElement, Widget};
    fn rect(r: Rect) -> String {
        format!("({}, {})-({}, {})", r.left, r.top, r.right, r.bottom)
    }
    fn element(v: &ViewElement, within: Rect, depth: usize) -> Res {
        let at = v.bounds.place(within);
        let mut line = format!(
            "{:depth$}{} {}",
            "",
            v.name,
            v.kind.as_deref().unwrap_or("?")
        );
        line += &format!(" {}", rect(at));
        if !v.when.is_empty() {
            line += &format!(" when {}", v.when.join("+"));
        }
        if let Some(t) = &v.texture {
            line += &format!(" {t}");
        }
        if let Some(t) = &v.text {
            line += &format!(" {t:?}");
        }
        if let Some(f) = &v.font {
            line += &format!(" font {f}");
        }
        if v.colour != [1.0; 3] {
            line += &format!(" colour {:?}", v.colour);
        }
        if let Some(t) = &v.tiles {
            line += &format!(
                " tiles {} {} {} {} {} {}",
                t.corners, t.left, t.right, t.top, t.bottom, t.center
            );
        }
        outln!("{line}");
        for c in &v.children {
            element(c, at, depth + 2)?;
        }
        Ok(())
    }
    fn widget(w: &Widget, within: Rect, depth: usize) -> Res {
        let at = w.bounds(within);
        let hidden = if w.visible { "" } else { " hidden" };
        let kind = w.kind.as_deref().unwrap_or("?");
        outln!("{:depth$}[{}] {kind}{hidden} {}", "", w.name, rect(at));
        if let Some(v) = &w.view {
            element(v, within, depth + 2)?;
        }
        for v in &w.parts {
            element(v, at, depth + 2)?;
        }
        for c in &w.children {
            widget(c, at, depth + 2)?;
        }
        Ok(())
    }
    let game = GameData::open(dir.as_ref())?;
    let widgets = match menu {
        Some(file) => game.menu_widgets(file).into(),
        None => game.game_widgets(),
    };
    let picked = widgets.iter().filter(|w| name.is_none_or(|n| w.name == n));
    for w in picked {
        widget(w, Rect::SCREEN, 0)?;
    }
    Ok(())
}

fn coverage(dir: &str, kind: Option<&str>) -> Res {
    let coverage = GameData::open(dir.as_ref())?.coverage();
    match kind {
        None => {
            let mut kinds: BTreeMap<&str, Count> = BTreeMap::new();
            let mut total = Count::default();
            for (path, _, count) in coverage.keys() {
                let kind = path.split('/').next().unwrap_or(path);
                add(kinds.entry(kind).or_default(), count);
                add(&mut total, count);
            }
            let mut kinds: Vec<_> = kinds.into_iter().collect();
            kinds.sort_by_key(|(k, c)| (std::cmp::Reverse(c.read + c.unread), *k));
            outln!("{:>8} {:>8} {:>5}  kind", "read", "fields", "");
            for (kind, c) in kinds {
                let note = match tgdata::READ_BY_HAND.contains(&kind) {
                    true => "  (some fields read by hand, not counted)",
                    false => "",
                };
                outln!("{}  {kind}{note}", row(c));
            }
            outln!("{}  (all)", row(total));
        }
        Some(kind) => {
            let kind = kind.to_ascii_lowercase();
            outln!("{:>8} {:>8}  key", "read", "unread");
            for (path, key, c) in coverage.keys() {
                if path.split('/').next() == Some(kind.as_str()) {
                    outln!("{:>8} {:>8}  {path}/{key}", c.read, c.unread);
                }
            }
        }
    }
    Ok(())
}

/// Each audio whose id contains `filter`, ignoring case.
fn audio(dir: &str, filter: &str) -> Res {
    let filter = filter.to_ascii_lowercase();
    let all = GameData::open(dir.as_ref())?.audio();
    let mut audio: Vec<_> = (all.iter())
        .filter(|(id, _)| matches(id, &filter))
        .collect();
    audio.sort_by(|a, b| a.0.cmp(b.0));
    let mut missing = 0;
    for (id, a) in &audio {
        let files = [&a.leadin, &a.files, &a.fallout].map(|f| f.len());
        outln!(
            "{id}  {:?}  {} files",
            a.category,
            files.iter().sum::<usize>()
        );
        for f in a.leadin.iter().chain(&a.files).chain(&a.fallout) {
            outln!("    {f}");
        }
        for f in &a.missing {
            outln!("    missing: {f}");
        }
        missing += a.missing.len();
    }
    outln!("{} audio, {missing} missing files", audio.len());
    Ok(())
}

/// The audio of each object template whose id contains `filter`, ignoring
/// case, with a `?` on audio that isn't defined.
fn cues(dir: &str, filter: &str) -> Res {
    let filter = filter.to_ascii_lowercase();
    let game = GameData::open(dir.as_ref())?;
    let audio = game.audio();
    let fighters = game.fighters();
    let mut objects: Vec<_> = game
        .object_audio()
        .into_iter()
        .filter(|(id, _)| matches(id, &filter))
        .collect();
    objects.sort_by(|a, b| a.0.cmp(&b.0));
    let mut undefined = BTreeMap::new();
    let mut line = |event: &str, id: &tgdata::Id| -> std::io::Result<()> {
        let mark = match audio.contains_key(id) {
            true => "",
            false => {
                *undefined.entry(id.to_string()).or_insert(0) += 1;
                " ?"
            }
        };
        writeln!(std::io::stdout(), "    {event}: {id}{mark}")
    };
    for (id, a) in &objects {
        outln!("{id}");
        let events = [
            ("selected", &a.selected),
            ("commanded", &a.commanded),
            ("commanded aggressive", &a.commanded_aggressive),
            ("created", &a.created),
            ("destroyed", &a.destroyed),
            ("start moving", &a.start_moving),
            ("stop moving", &a.stop_moving),
            ("disturbed", &a.disturbed),
        ];
        for (event, cues) in events {
            for c in cues {
                line(event, &c.audio)?;
            }
        }
        for (state, c) in &a.entered {
            line(&format!("entered {state}"), &c.audio)?;
        }
        for (state, c) in &a.left {
            line(&format!("left {state}"), &c.audio)?;
        }
        for anim in &a.animations {
            line(&format!("animation {}", anim.kind), &anim.audio)?;
        }
        for (i, w) in fighters.get(id).iter().flat_map(|f| &f.weapons).enumerate() {
            for c in &w.sounds {
                line(&format!("weapon {i}"), &c.audio)?;
            }
        }
    }
    outln!("{} templates with audio", objects.len());
    for (id, n) in undefined {
        outln!("undefined: {id} ({n})");
    }
    Ok(())
}

fn campaigns(dir: &str) -> Res {
    let game = GameData::open(dir.as_ref())?;
    for c in game.campaigns() {
        let after = c
            .depends_on
            .map_or(String::new(), |d| format!(", after {d}"));
        outln!("{} {:?}{after}", c.id, c.name);
        for m in &c.missions {
            let (kind, path) = match &m.kind {
                tgdata::MissionKind::Playable(p) => ("map", p),
                tgdata::MissionKind::Cutscene(p) => ("cutscene", p),
                tgdata::MissionKind::Cinematic(p) => ("video", p),
            };
            let found = match &m.kind {
                tgdata::MissionKind::Cinematic(_) => game.exists(path),
                _ => game.find_map(path).is_some(),
            };
            let missing = if found { "" } else { " (missing)" };
            let pictures = if m.loading_pictures.is_some() {
                ""
            } else {
                ", no loading pictures"
            };
            let last = if m.last { ", last" } else { "" };
            outln!("  {:?}: {kind} {path}{missing}{pictures}{last}", m.name);
        }
    }
    Ok(())
}

fn world_war(dir: &str) -> Res {
    let game = GameData::open(dir.as_ref())?;
    let armies = game.metagame_armies();
    let divisions = game.metagame_divisions();
    let named = |id: &Id| {
        armies
            .get(id)
            .map_or(format!("{id} (missing)"), |a| a.name.clone())
    };
    for c in game.dynamic_campaigns() {
        outln!(
            "{} {:?}, played by {}, on {}, from {}/{}",
            c.id,
            c.name,
            c.player,
            c.map,
            c.month,
            c.year
        );
        for k in &c.kingdoms {
            let capital = k.capital.as_ref().map_or("none", Id::as_str);
            outln!(
                "  {} {:?}: capital {capital}, {} money, wins with {} capitals",
                k.id,
                k.name,
                k.starting_money,
                k.capital_captures
            );
            for t in &k.territories {
                let armies: Vec<String> = t.armies.iter().map(named).collect();
                let back = t
                    .liberates_to
                    .as_ref()
                    .map_or(String::new(), |l| format!(" (liberates to {l})"));
                outln!("    {}{back}: {}", t.id, armies.join(", "));
            }
            let sold: Vec<String> = (k.shop.armies.iter().chain(&k.shop.divisions))
                .map(|(id, cost)| match divisions.get(id) {
                    Some(d) => format!("{} {cost}", d.name),
                    None => format!("{} {cost}", named(id)),
                })
                .collect();
            outln!(
                "    shop: {}, {} technologies",
                sold.join(", "),
                k.shop.technologies.len()
            );
        }
        for t in &c.teams {
            let sides: Vec<&str> = t.kingdoms.iter().map(Id::as_str).collect();
            outln!("  team {} {:?}: {}", t.id, t.name, sides.join(", "));
        }
    }
    for m in game.metagame_maps().values() {
        outln!("map {} {:?} {:?}", m.id, m.name, m.size);
        for t in &m.territories {
            let links: Vec<&str> = t.links.iter().map(|l| l.territory.as_str()).collect();
            outln!(
                "  {} {:?} {:?} {:?}, {} production: {}",
                t.id,
                t.name,
                t.kind,
                t.location,
                t.production,
                links.join(", ")
            );
        }
    }
    Ok(())
}

fn random_maps(dir: &str) -> Res {
    let game = GameData::open(dir.as_ref())?;
    let terrains = game.painted_terrains();
    for s in game.random_map_setups() {
        let unlisted = if s.listed { "" } else { ", unlisted" };
        let biome = s.biome.as_ref().map_or("", Id::as_str);
        let ground = (s.biome.as_ref())
            .and_then(|b| game.biome_terrains(b).into_iter().next())
            .map_or(String::new(), |t| format!(", on {t}"));
        outln!("{} {:?}, {biome}{ground}{unlisted}", s.id, s.name);
        let suns: Vec<&str> = s.suns.iter().map(Id::as_str).collect();
        let weathers: Vec<&str> = s.weathers.iter().map(Id::as_str).collect();
        outln!("  suns {}; weathers {}", suns.join(","), weathers.join(","));
        for size in &s.sizes {
            let (min, max) = size.recommended;
            outln!("  size {}x{}, {min}-{max} sides", size.width, size.height);
        }
        for r in &s.rules {
            let hidden = if r.shown { "" } else { ", fixed" };
            outln!(
                "  rule {} = {:?}{hidden}",
                r.id,
                r.default.as_deref().unwrap_or("")
            );
        }
        for b in &s.brushes {
            let [lo, hi] = b.range;
            let slider = if b.shown { "slider" } else { "random" };
            let same = if b.override_same {
                ", sets its terrain"
            } else {
                ""
            };
            let painted = terrains.get(&b.terrain);
            let kind = painted.map_or("unknown".into(), |t| format!("{:?}", t.kind));
            let variations = painted.map_or(0, |t| t.variations.len());
            outln!(
                "  {:?} {} ({kind}, {variations} variations) {lo}-{hi}, {slider}{same}",
                b.kind,
                b.terrain
            );
        }
        for k in &s.kingdoms {
            let kind = match (k.independent, k.playable) {
                (true, _) => "independent",
                (false, true) => "playable",
                (false, false) => "computer",
            };
            outln!("  kingdom {} {:?}, {kind}", k.id, k.name);
        }
        for g in &s.groups {
            let [lo, hi] = g.range;
            let kind = if g.actor { "actors" } else { "doodads" };
            let side = g
                .side
                .as_ref()
                .map_or(String::new(), |k| format!(" for {k}"));
            let spread = if g.balanced { ", balanced" } else { "" };
            outln!(
                "  group {} ({kind}{side}) {lo}-{hi}, {} required, {} drawn{spread}",
                g.id,
                g.required.len(),
                g.objects.len()
            );
            for r in &g.restrictions {
                let named: Vec<_> = r.groups.iter().map(|g| g.as_str()).collect();
                outln!(
                    "    apart from {} by {}/{}",
                    named.join(" "),
                    r.least,
                    r.wanted
                );
            }
        }
        for n in &s.noise {
            let [lo, hi] = n.count;
            outln!("  noise {lo}-{hi} bumps per {} m", n.reference_size);
        }
        let h = s.heroes;
        let shown = if h.shown { "" } else { ", not offered" };
        outln!("  heroes {}-{}{shown}", h.min, h.max);
    }
    Ok(())
}

fn profile(dir: &str, id: &str) -> Res {
    let game = GameData::open(std::path::Path::new(dir))?;
    let profile = game
        .profile(&tgdata::Id::from(id))
        .ok_or(format!("no profile {id}"))?;
    writeln!(std::io::stdout(), "{profile:#?}")?;
    Ok(())
}

fn factions(dir: &str) -> Res {
    let game = GameData::open(dir.as_ref())?;
    let rules = game.experience_rules();
    outln!(
        "starting {}, +{} a second",
        rules.starting,
        rules.per_second
    );
    let operations = game.special_operations();
    for nation in game.nations() {
        for g in &nation.factions {
            let max = g
                .experience_max
                .map_or("none".to_string(), |m| m.to_string());
            let computer = g.computer_name.as_deref().unwrap_or("none");
            outln!(
                "{} {} (max {max}, public {}, computer {computer})",
                nation.id,
                g.name,
                g.public
            );
            for o in &g.operations {
                let Some(op) = operations.get(&o.id) else {
                    outln!("  {} (cost {}): no definition", o.id, o.cost);
                    continue;
                };
                let area = op.area.as_deref().unwrap_or("-");
                let icon = op.icon.as_deref().unwrap_or("-");
                let marker = (op.marker.as_ref())
                    .map_or("-".to_string(), |m| format!("{} {}", m.vfx, m.size));
                outln!(
                    "  {} [{}] cost {}, recharge {}, area {area}, marker {marker}, {icon}",
                    op.name,
                    o.id,
                    o.cost,
                    op.recharge
                );
                for l in &op.effects {
                    outln!("    {}{}", if l.indented { "  " } else { "" }, l.text);
                }
                outln!("    {}", op.description.as_deref().unwrap_or("-"));
            }
        }
    }
    Ok(())
}

fn messages(dir: &str) -> Res {
    let game = GameData::open(dir.as_ref())?;
    for k in game.message_kinds() {
        let icon = k.icon.as_deref().unwrap_or("-");
        let filter = k.filter.as_deref().unwrap_or("-");
        outln!("{}\t{icon}\t{:?}\t{filter}", k.id, k.colour);
    }
    outln!();
    let mut numbered: Vec<_> = game.numbered().into_iter().collect();
    numbered.sort();
    outln!("numbered: {}", numbered.len());
    for id in numbered {
        outln!("  {id}");
    }
    outln!();
    let mut events: Vec<_> = game.game_events().into_values().collect();
    events.sort_by(|a, b| a.id.cmp(&b.id));
    for e in events {
        let kind = e.kind.as_ref().map_or("-", |k| k.as_str());
        let filters = [&e.filter, &e.message_filter].map(|f| f.as_deref().unwrap_or("-"));
        let line = e.message.as_ref().map_or("-".into(), |m| format!("{m:?}"));
        outln!("{}\t{kind}\t{}\t{}\t{line}", e.id, filters[0], filters[1]);
    }
    Ok(())
}

/// The effects of each object template whose id contains `filter`, ignoring
/// case, with a `?` on effects that aren't defined and each effect's kind.
fn effects(dir: &str, filter: &str) -> Res {
    let filter = filter.to_ascii_lowercase();
    let game = GameData::open(dir.as_ref())?;
    let vfx = game.vfx();
    let fighters = game.fighters();
    let mut objects: Vec<_> = game
        .object_effects()
        .into_iter()
        .filter(|(id, _)| matches(id, &filter))
        .collect();
    objects.sort_by(|a, b| a.0.cmp(&b.0));
    let mut undefined = BTreeMap::new();
    let mut line = |event: &str, c: &tgdata::VfxCue| -> std::io::Result<()> {
        let what = match vfx.get(&c.vfx) {
            Some(v) => {
                let mut what = match &v.model {
                    Some(m) => format!("{} {m}", v.category),
                    None => v.category.clone(),
                };
                if v.permanent {
                    what += " permanent";
                }
                if let Some(d) = v.duration {
                    what += &format!(" {d}s");
                }
                what
            }
            None => {
                *undefined.entry(c.vfx.to_string()).or_insert(0) += 1;
                "?".into()
            }
        };
        let verb = if c.stop { "stop " } else { "" };
        let at = c.location.as_deref().unwrap_or("");
        let mut extra = String::new();
        if let Some(d) = c.duration {
            extra += &format!(" for {d}s");
        }
        if c.delay > 0.0 {
            extra += &format!(" after {}s", c.delay);
        }
        if c.every > 1 {
            extra += &format!(" every {}", c.every);
        }
        if !c.attached {
            extra += " detached";
        }
        if let Some(t) = &c.terrain {
            extra += &format!(" on {t}");
        }
        let flags = c.targets.required.iter().map(|f| format!("+{f}"));
        let flags: Vec<_> = flags
            .chain(c.targets.excluded.iter().map(|f| format!("-{f}")))
            .collect();
        if !flags.is_empty() {
            extra += &format!(" if {}", flags.join(","));
        }
        writeln!(
            std::io::stdout(),
            "    {event}: {verb}{} at {} {at}{extra}  ({what})",
            c.vfx,
            c.at
        )
    };
    for (id, e) in &objects {
        outln!("{id}");
        let events = [
            ("created", &e.created),
            ("destroyed", &e.destroyed),
            ("constructed", &e.constructed),
            ("start moving", &e.start_moving),
            ("stop moving", &e.stop_moving),
            ("disturbed", &e.disturbed),
        ];
        for (event, cues) in events {
            for c in cues {
                line(event, c)?;
            }
        }
        for (state, c) in &e.entered {
            line(&format!("entered {state}"), c)?;
        }
        for (state, c) in &e.left {
            line(&format!("left {state}"), c)?;
        }
        for h in &e.health {
            line(&format!("health {:?} {}", h.trigger, h.health), &h.cue)?;
        }
    }
    for (id, f) in fighters.iter().filter(|(id, _)| matches(id, &filter)) {
        for (i, w) in f.weapons.iter().enumerate() {
            let e = &w.effects;
            for (event, cues) in [
                ("start", &e.start),
                ("shot", &e.shot),
                ("per target", &e.per_target),
                ("end", &e.end),
            ] {
                for c in cues {
                    line(&format!("{id} weapon {i} {event}"), c)?;
                }
            }
        }
    }
    outln!(
        "{} templates with effects, {} effects",
        objects.len(),
        vfx.len()
    );
    for (id, n) in undefined {
        outln!("undefined: {id} ({n})");
    }
    Ok(())
}

/// Whether `id` contains `filter`, which is lower-case, ignoring case.
fn matches(id: &Id, filter: &str) -> bool {
    id.as_str().to_ascii_lowercase().contains(filter)
}

fn add(total: &mut Count, count: Count) {
    total.read += count.read;
    total.unread += count.unread;
}

/// Fields read, fields in all, and the share read.
fn row(c: Count) -> String {
    let all = c.read + c.unread;
    format!("{:>8} {:>8} {:>4}%", c.read, all, 100 * c.read / all.max(1))
}
