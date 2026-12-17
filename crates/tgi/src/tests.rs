use super::*;

fn ok(text: &str) -> Block {
    let p = parse(text);
    assert_eq!(p.warnings, [], "unexpected warnings");
    p.root
}

fn first(block: &Block) -> &Block {
    block.blocks().next().unwrap()
}

fn first_of<'a>(block: &'a Block, kind: &'a str) -> &'a Block {
    block.blocks_of(kind).next().unwrap()
}

fn warnings(text: &str) -> Vec<String> {
    parse(text)
        .warnings
        .into_iter()
        .map(|w| format!("{}: {}", w.line, w.message))
        .collect()
}

#[test]
fn braced_and_ini_style_blocks() {
    let root = ok("
[Thing Template=BaseTank]
{
    IDS = test_tank
    name = \"#test_tank_name\"
    [Body]
    health = 200
    defense = 1
    [Mover]
    speed = 3
    [Abilities]
    {
        [Ability Template=Gun]
        range = 10
    }
}
");
    let thing = first(&root);
    assert_eq!(
        (thing.kind(), thing.attr("template"), thing.braced),
        (Some("Thing"), Some("BaseTank"), true)
    );
    assert_eq!(thing.value("ids"), Some("test_tank"));
    assert!(thing.field("name").unwrap().quoted);

    let kinds: Vec<_> = thing.blocks().map(|b| b.kind().unwrap()).collect();
    assert_eq!(kinds, ["Body", "Mover", "Abilities"]);
    let body = first_of(thing, "body");
    assert_eq!(
        (body.value("health"), body.value("defense"), body.braced),
        (Some("200"), Some("1"), false)
    );
    assert_eq!(body.line, 6);
    let gun = first(first_of(thing, "Abilities"));
    assert_eq!(gun.value("range"), Some("10"));
}

#[test]
fn ini_sections_at_top_level() {
    let root = ok("[A]\nx = 1\n[B]\ny = 2\n");
    let names: Vec<_> = root
        .blocks()
        .map(|b| (b.kind().unwrap(), b.fields().count()))
        .collect();
    assert_eq!(names, [("A", 1), ("B", 1)]);
}

#[test]
fn schema_fields() {
    let root = ok(
        "[template Body]\n{\n\tfixed\thealth\n\tflag destructible = true\n\tstring icon = NULL\n\t[optional OnDeath template=Ability]\n}",
    );
    let t = first(&root);
    assert_eq!((t.kind(), t.name()), (Some("template"), Some("Body")));
    let f: Vec<_> = t
        .fields()
        .map(|f| (f.ty.as_deref(), f.key.as_str(), f.value.as_deref()))
        .collect();
    assert_eq!(
        f,
        [
            (Some("fixed"), "health", None),
            (Some("flag"), "destructible", Some("true")),
            (Some("string"), "icon", Some("NULL"))
        ]
    );
    let opt = first(t);
    assert_eq!(
        (opt.header.words.as_slice(), opt.attr("Template")),
        (
            &["optional".to_string(), "OnDeath".into()][..],
            Some("Ability")
        )
    );
}

#[test]
fn typed_values() {
    let root = ok(
        "scale = 1.5\nbad = x\ninvisible = TRUE\nvisible = false\nquoted = \" 2 \"\non = 1\noff = 0",
    );
    assert_eq!(root.parse_value::<f32>("SCALE"), Some(1.5));
    assert_eq!(root.parse_value::<f32>("bad"), None);
    assert_eq!(root.parse_value::<f32>("missing"), None);
    assert_eq!(root.parse_value::<i32>("quoted"), Some(2));
    assert!(root.flag("invisible"));
    assert!(!root.flag("visible"));
    assert!(!root.flag("missing"));
    assert!(root.flag("on") && !root.flag("off"));
}

#[test]
fn comments() {
    let root = ok(
        "/* header\n   comment */[A] ; trailing\n;; whole line\nurl = http://example.com/x ; note\ntip = \"a;b\" ;\"old text\"\n[B]/* x */ ",
    );
    assert_eq!(root.blocks().count(), 2);
    let a = first(&root);
    assert_eq!(a.line, 2);
    assert_eq!(a.value("url"), Some("http://example.com/x"));
    assert_eq!(a.value("tip"), Some("a;b"));
}

#[test]
fn header_attribute_spacing() {
    let h = |s: &str| first(&ok(s)).header.clone();
    let attrs = |s: &str| h(s).attrs;
    assert_eq!(
        attrs("[Set template = Chars]"),
        [("template".into(), "Chars".into())]
    );
    assert_eq!(
        attrs("[Set template= Chars]"),
        [("template".into(), "Chars".into())]
    );
    assert_eq!(
        attrs("[Set template =Chars]"),
        [("template".into(), "Chars".into())]
    );
    let h2 = h("[Template X Template=Y Inherit=Z]");
    assert_eq!(h2.words, ["Template", "X"]);
    assert_eq!(
        h2.attrs,
        [
            ("Template".into(), "Y".into()),
            ("Inherit".into(), "Z".into())
        ]
    );
}

#[test]
fn block_after_closing_brace_on_same_line() {
    let root = ok("[A]\n{\n}[B]\n{\n}");
    assert_eq!(root.blocks().count(), 2);
}

#[test]
fn empty_braces_and_key_with_bracket() {
    let root = ok("[A]\n{}\n[Strings]\nkey_[ = \"[\"");
    assert_eq!(root.blocks().nth(1).unwrap().value("key_["), Some("["));
}

#[test]
fn lenient_with_warnings() {
    assert_eq!(
        warnings("[Thing template=X\n{\n}"),
        ["1: header missing ']'"]
    );
    assert_eq!(warnings("[D = Template=D]"), ["1: stray '=' in header"]);
    assert_eq!(
        warnings("[Font] notes about the font"),
        ["1: ignoring text after header: \"notes about the font\""]
    );
    assert_eq!(warnings("}"), ["1: unmatched '}'"]);
    assert_eq!(
        warnings("[A]\n{\nx = 1"),
        ["1: block not closed before end of file"]
    );
    assert_eq!(warnings("/* never ends"), ["1: unterminated /* comment"]);

    assert_eq!(warnings("{\n}"), ["1: '{' without a preceding header"]);

    let root = parse("[Thing template=X\n{\n a = 1\n}").root;
    let t = first(&root);
    assert_eq!((t.attr("template"), t.value("a")), (Some("X"), Some("1")));
}

#[test]
fn brace_after_section_fields_continues_section() {
    let p = parse("[Thing]\n{\n\t[Size]\n\tscale = 1\n\t{\n\t\tradius = 11\n\t}\n\t[Next]\n}");
    assert_eq!(
        p.warnings,
        [Warning {
            line: 5,
            message: "'{' after the section's fields; continuing the section".into(),
            rejects: false,
        }]
    );
    let thing = first(&p.root);
    let size = first_of(thing, "Size");
    assert_eq!(
        (size.value("scale"), size.value("radius")),
        (Some("1"), Some("11"))
    );
    assert_eq!(thing.blocks().count(), 2);
}

#[test]
fn unbalanced_quote_kept_literally() {
    let root = ok("[A]\ntexture = a/b.tga\"");
    assert_eq!(first(&root).value("texture"), Some("a/b.tga\""));
}

#[test]
fn inheritance() {
    let schema = ok("
[template Thing]
{
    [View]
    {
        [list TextureSearchPath]
    }
    [PropertiesComponent]
    {
        [list Property]
    }
}
");
    let files = ok("
[Template Base Template=Thing]
{
    health = 100
    [View]
    {
        [TextureSearchPath]
        path = /Shared
        [AspectNormal Template=Aspect]
        {
            [Animation]
            ids = idle
        }
    }
    [PropertiesComponent]
    {
        [Property]
        property_ids = a
    }
}
[template Middle inherit=base]
{
    health = 200
    [Size]
    scale_min = 2
    [View]
    {
        resource_prefix = Corps/Corps
        [AspectNormal]
        skin = corps.dds
    }
}
[Thing Template=Middle]
{
    IDS = corps
    [PropertiesComponent]
    {
        [Property]
        property_ids = b
    }
    [Size]
    scale_min = 3
}
[Template Loop1 Template=Loop2]
x = 1
[Template Loop2 Template=Loop1]
x = 2
[Thing Template=Loop1]
[Thing Template=Missing]
y = 1
");
    let templates = Templates::new([&schema, &files]);
    let things: Vec<&Block> = files.blocks_of("Thing").collect();
    let corps = templates.resolve(things[0]);
    assert_eq!(corps.header, things[0].header);
    assert_eq!(
        (corps.value("ids"), corps.value("health")),
        (Some("corps"), Some("200"))
    );
    let size: Vec<_> = corps.blocks_of("Size").collect();
    assert_eq!(size.len(), 1);
    assert_eq!(size[0].value("scale_min"), Some("3"));

    let view = first_of(&corps, "View");
    assert_eq!(view.value("resource_prefix"), Some("Corps/Corps"));
    assert_eq!(view.blocks_of("TextureSearchPath").count(), 1);
    let normal: Vec<_> = view.blocks_of("AspectNormal").collect();
    assert_eq!(normal.len(), 1);
    assert_eq!(
        (normal[0].attr("template"), normal[0].value("skin")),
        (Some("Aspect"), Some("corps.dds"))
    );
    assert_eq!(normal[0].blocks_of("Animation").count(), 1);

    let properties: Vec<_> = corps
        .blocks_of("PropertiesComponent")
        .flat_map(|c| c.blocks_of("Property"))
        .filter_map(|p| p.value("property_ids"))
        .collect();
    assert_eq!(properties, ["a", "b"]);

    let looped = templates.resolve(things[1]);
    assert_eq!(looped.value("x"), Some("1"));
    assert_eq!(&templates.resolve(things[2]), things[2]);
}

#[test]
fn nested_block_naming_another_template() {
    let schema = ok("[template Definition]\n{\n[list Effect]\n}");
    let files = ok("
[Template Attack Template=Definition]
{
    range = 1
    [Effect]
    kind = base
}
[Template Grenade Inherit=Attack]
{
    range = 9
    recharge_time = 15
    area = 2
}
[Template GrenadeUse]
{
    [Definition Template=Attack]
    {
        recharge_time = 0.5
        area = 1
    }
}
[Ability Template=GrenadeUse]
{
    [Definition Template=Grenade]
    area = 3
}
");
    let templates = Templates::new([&schema, &files]);
    let ability = templates.resolve(first_of(&files, "Ability"));
    let definition = first_of(&ability, "Definition");
    // The block it merges into, then its own template, then its own fields.
    assert_eq!(definition.value("range"), Some("9"));
    assert_eq!(definition.value("recharge_time"), Some("15"));
    assert_eq!(definition.value("area"), Some("3"));
    assert_eq!(definition.blocks_of("Effect").count(), 1);
    assert_eq!(definition.attr("template"), None);
}

#[test]
fn nested_block_naming_its_enclosing_templates_template() {
    let schema = ok("[template Definition]\n{\n[list Effect]\n}");
    let files = ok("
[Template Base Template=Definition]
{
    recharge_time = 1.5
    targets = building
    [Effect]
    kind = base
}
[Template Repair Inherit=Base]
{
    name = repair
}
[Template Ability]
{
    [Definition Template=Definition]
    {
        IDS = null
    }
}
[Template RepairLocal Inherit=Ability]
{
    [Definition Template=Repair]
    {
        recharge_time = 0.0
    }
}
[Ability Template=RepairLocal]
{
    [Definition Template=Repair]
    {
        amount = 5
    }
}
[Ability Template=RepairLocal]
{
    [Definition]
    amount = 8
}
");
    let templates = Templates::new([&schema, &files]);
    for (ability, amount) in files.blocks_of("Ability").zip(["5", "8"]) {
        let ability = templates.resolve(ability);
        let definition = first_of(&ability, "Definition");
        // What the enclosing template's section sets beats its template's
        // chain, whose own fields still come through.
        assert_eq!(definition.value("recharge_time"), Some("0.0"));
        assert_eq!(definition.value("targets"), Some("building"));
        assert_eq!(definition.value("name"), Some("repair"));
        assert_eq!(definition.value("amount"), Some(amount));
        assert_eq!(definition.blocks_of("Effect").count(), 1);
        assert_eq!(definition.attr("template"), None);
    }
}

#[test]
fn nested_block_naming_a_template_outside_its_line_is_refused() {
    let files = ok("
[Template Attack]
[Template Rifle Template=Attack]
[Template Heal]
[Template Gun]
{
    [Definition Template=Attack]
}
[Ability Template=Gun]
{
    [Definition Template=Rifle]
}
[Ability Template=Gun]
{
    [Definition Template=Heal]
}
[Ability Template=Gun]
{
    [Definition Template=Missing]
}
");
    let templates = Templates::new([&files]);
    let refused: Vec<bool> = (files.blocks_of("Ability"))
        .map(|a| templates.try_resolve(a).is_err())
        .collect();
    assert_eq!(refused, [false, true, false]);
}

#[test]
fn template_cycle_through_nested_block() {
    let files = ok("
[Template A Template=B]
{
[View Template=X]
}
[Template B]
{
[View Template=A]
}
[Template X]
{
}
[Thing Template=A]
[Template T]
{
[X Template=T]
{
[X Template=U]
}
}
");
    let templates = Templates::new([&files]);
    let thing = templates.resolve(first_of(&files, "Thing"));
    assert_eq!(thing.blocks_of("View").count(), 1);
    let t = templates.get("T").unwrap();
    let nested = first_of(t, "X");
    assert_eq!(templates.resolve(nested).blocks_of("X").count(), 1);
}

#[test]
fn merges_built_from_different_templates_are_no_cycle() {
    // Mid re-templates Outer to P and Inner to Q. Thing then re-templates
    // Outer, and Inner within it, both to X: two merges onto blocks built
    // from different templates, so X's fields override Q's in each.
    let files = ok("
[Template Base]
{
[Outer Template=P0]
{
[Inner Template=Q0]
}
}
[Template Mid Template=Base]
{
[Outer Template=P]
{
[Inner Template=Q]
}
}
[Template Q]
{
v = q
}
[Template X]
{
v = x
}
[Thing Template=Mid]
{
[Outer Template=X]
{
[Inner Template=X]
}
}
");
    let templates = Templates::new([&files]);
    let thing = templates.resolve(first_of(&files, "Thing"));
    let inner = templates.resolve(first_of(first_of(&thing, "Outer"), "Inner"));
    assert_eq!(inner.value("v"), Some("x"));
}

#[test]
fn slot_declarations_are_kept_apart() {
    let schema = ok("
[template Base]
{
    [list Property]
    [optional OnDeath]
}
[template Child template=Base]
{
    [list Upgrade]
    [optional OnBirth]
    [list Property]
    {
        x = 1
    }
}
");
    let templates = Templates::new([&schema]);
    let child = templates.resolve(templates.get("Child").unwrap());
    let slots: Vec<_> = child
        .blocks()
        .map(|b| format!("{} {}", b.kind().unwrap(), b.name().unwrap()))
        .collect();
    assert_eq!(
        slots,
        [
            "list Property",
            "optional OnDeath",
            "list Upgrade",
            "optional OnBirth"
        ]
    );
    assert_eq!(first(&child).value("x"), Some("1"));
}

#[test]
fn block_comments_start_anywhere_but_in_line_comments() {
    let root = ok("[A]\nx = 1 ; note /* still open\ny = 2\nz = \"a /* b */ c\"\nw = 1/* cut */2\n");
    let a = first(&root);
    assert_eq!(
        (a.value("x"), a.value("y"), a.value("z"), a.value("w")),
        (Some("1"), Some("2"), Some("a  c"), Some("12"))
    );

    // One opened in quotes runs on past the line, taking the closing quote.
    let text = "[A]\nname = \"a /* b\"\nskipped = 1 */\nnext = 2\n";
    let root = parse(text).root;
    let a = first(&root);
    assert_eq!((a.value("name"), a.value("skipped")), (Some("\"a"), None));
    assert_eq!(
        (a.field("next").unwrap().line, a.value("next")),
        (4, Some("2"))
    );
    assert_eq!(warnings(text), ["2: name value missing its closing quote"]);
    assert!(parse(text).rejected());
    assert!(!parse("[A]\nx = 1 /* open\n").rejected());
}

#[test]
fn block_comment_closes_from_its_star() {
    let root = ok("[A]\nx = 1\n/*/\ny = 2\nz = 3\n");
    let a = first(&root);
    assert_eq!(
        (a.value("x"), a.value("y"), a.value("z")),
        (Some("1"), Some("2"), Some("3"))
    );
}

#[test]
fn retemplated_block_keeps_inherited_attributes() {
    let root = ok("
[Template Base]
{
    [View Template=X Layer=3]
}
[Template X]
[Template Y Template=X]
[Thing Template=Base]
{
    [View Template=Y]
}
");
    let templates = Templates::new([&root]);
    let thing = templates.resolve(first_of(&root, "Thing"));
    let view = first_of(&thing, "View");
    assert_eq!(view.header.attrs, [("Layer".to_string(), "3".to_string())]);
}

#[test]
fn templates_last_as_long_as_their_file() {
    let schema = ok("[Template Base]\n{\n\tx = 1\n}\n");
    let unit = ok("[Template Local Template=Base]\n{\n\ty = 2\n}\n[Thing Template=Local]\n{\n}\n");
    // Its own template of the same name is no clash, as the first let its go.
    let other = ok("[Template Local]\n{\n\ty = 3\n}\n[Thing Template=Local]\n{\n}\n");
    // Defining one still loaded fails the whole file.
    let clash = ok("[Template Base]\n{\n}\n[Thing Template=Base]\n{\n}\n");
    let after = ok("[Thing Template=Local]\n{\n}\n");
    let scoped = Templates::scoped([&schema, &unit, &other, &clash, &after]);
    let y = |i: usize, root: &Block| {
        let t = scoped[i].as_ref().unwrap();
        let thing = t.resolve(first_of(root, "Thing"));
        (
            thing.value("x").map(str::to_string),
            thing.value("y").map(str::to_string),
        )
    };
    assert_eq!(y(1, &unit), (Some("1".into()), Some("2".into())));
    assert_eq!(y(2, &other), (None, Some("3".into())));
    assert!(scoped[3].is_none());
    assert_eq!(y(4, &after), (None, None));
}

#[test]
fn a_blocks_lineage_is_the_templates_it_inherits_from_nearest_first() {
    let files = ok("[Template Unit]\n\
         [Template Hero Inherit=Unit]\n\
         [Template K2Hero template=Hero]\n\
         [Template Loop1 Template=Loop2]\n\
         [Template Loop2 Template=Loop1]\n\
         [Unit Template=K2Hero]\n\
         [Thing Template=Loop1]\n\
         [Thing Template=Missing]\n\
         [Thing]\n");
    let templates = Templates::new([&files]);
    let things: Vec<&Block> = (files.blocks())
        .filter(|b| !b.kind().unwrap_or("").eq_ignore_ascii_case("template"))
        .collect();
    let lineage = |i: usize| templates.lineage(things[i]);
    assert_eq!(lineage(0), ["k2hero", "hero", "unit"]);
    assert_eq!(lineage(1), ["loop1", "loop2"]);
    assert_eq!(lineage(2), ["missing"]);
    assert!(lineage(3).is_empty());
}

#[test]
fn a_typed_line_its_value_cant_be_rejects_the_file() {
    for line in [
        "int x = abc",
        "float x = 200 }",
        "bool x = \"true\"",
        "string x = \"rhand\"",
    ] {
        assert!(parse(&format!("[A]\n{line}\n")).rejected(), "{line}");
    }
    for line in [
        "int x = 2",
        "float x = 4",
        "fixed x = 1.0",
        "bool x = true",
        "string x = rhand",
        "string x = 5",
        "string x = NULL",
        // Not a type the game names.
        "vector x = abc",
    ] {
        assert!(!parse(&format!("[A]\n{line}\n")).rejected(), "{line}");
    }
}

#[test]
fn list_entries_fill_in_from_their_list_section() {
    let files = ok("
[Template Effect]
{
    kind = base
    size = 1
    color = red
}
[Template Smoke Inherit=Effect]
{
    kind = smoke
    size = 4
}
[Template Body]
{
    [list WhenHealth Template=Effect]
    {
        size = 2
        delay = 5
    }
}
[Unit Template=Body]
{
    [WhenHealth]
    {
        delay = 7
    }
    [WhenHealth Template=Smoke]
    {
        color = grey
    }
}
");
    let templates = Templates::new([&files]);
    let unit = templates.resolve(first_of(&files, "Unit"));
    let entries: Vec<_> = unit
        .blocks_of("WhenHealth")
        .map(|b| templates.resolve(b))
        .collect();
    let read = |b: &Block, k: &str| b.value(k).map(str::to_string);
    // The section's fields, over its own template's, under the entry's.
    let [plain, smoke] = &entries[..] else {
        panic!("{entries:?}");
    };
    assert_eq!(read(plain, "size").as_deref(), Some("2"));
    assert_eq!(read(plain, "delay").as_deref(), Some("7"));
    assert_eq!(read(plain, "kind").as_deref(), Some("base"));
    // Naming another template: its own chain first, then the section.
    assert_eq!(read(smoke, "size").as_deref(), Some("4"));
    assert_eq!(read(smoke, "kind").as_deref(), Some("smoke"));
    assert_eq!(read(smoke, "delay").as_deref(), Some("5"));
    assert_eq!(read(smoke, "color").as_deref(), Some("grey"));
}

#[test]
fn a_section_is_a_list_only_where_its_block_s_templates_say_so() {
    let files = ok("
[Template Effect]
{
    type = none
}
[Template Ability]
{
    [list Effect Template=Effect]
    {
    }
}
[Template Modifier]
{
    [Effect Template=Effect]
    {
        size = 1
    }
}
[Ability Template=Ability]
{
    [Effect]
    {
        type = first
    }
    [Effect]
    {
        type = second
    }
}
[Modifier Template=Modifier]
{
    [Effect]
    {
        type = own
    }
}
");
    let templates = Templates::new([&files]);
    let types = |kind: &str| -> Vec<String> {
        templates
            .resolve(first_of(&files, kind))
            .blocks_of("Effect")
            .filter_map(|e| e.value("type").map(str::to_string))
            .collect()
    };
    assert_eq!(types("Ability"), ["first", "second"]);
    // A plain section elsewhere: the block's effect fills it in.
    assert_eq!(types("Modifier"), ["own"]);
    let modifier = templates.resolve(first_of(&files, "Modifier"));
    let effect = modifier.blocks_of("Effect").next().unwrap();
    assert_eq!(effect.value("size"), Some("1"));
}

#[test]
fn a_slot_s_template_makes_its_sections_lists() {
    let files = ok("
[Template Mover]
{
    [list WhenMoving]
}
[Template Actor]
{
    [optional Mover template=Mover]
}
[Template Tank Template=Actor]
{
    [Mover]
    {
        [WhenMoving]
        {
            sound = a
        }
        [WhenMoving]
        {
            sound = b
        }
    }
}
[Unit Template=Tank]
{
}
");
    let templates = Templates::new([&files]);
    let unit = templates.resolve(first_of(&files, "Unit"));
    let mover = unit.blocks_of("Mover").next().unwrap();
    let sounds: Vec<_> = mover
        .blocks_of("WhenMoving")
        .map(|b| b.value("sound"))
        .collect();
    assert_eq!(sounds, [Some("a"), Some("b")]);
}

#[test]
fn a_section_its_template_has_written_twice_rejects_the_file() {
    let rejection = |text: &str| {
        let root = ok(text);
        let templates = Templates::new([&root]);
        (root.blocks()).find_map(|b| templates.rejection(b))
    };
    let widget = "
[Template Widget]
{
    [View]
    [optional Tooltip]
    [list Child]
}
";
    // A section the template has, written twice under names differing in
    // case, or filling in an optional one.
    for repeat in ["[View]\n[view]", "[Tooltip]\n[Tooltip]"] {
        let text = format!("{widget}[Game Template=Widget]\n{{\n{repeat}\n}}\n");
        assert!(rejection(&text).is_some(), "{repeat}");
    }
    // A nested block naming no template takes its enclosing template's
    // section, so the same goes for it.
    let nested = "
[Template Panel]
{
    [Inner Template=Widget]
}
[Game Template=Panel]
{
    [Inner]
    {
        [View]
        [View]
    }
}
";
    assert!(rejection(&format!("{widget}{nested}")).is_some());
    // As do the sections nested in a block naming another template than
    // the one it fills in.
    let retemplated = "
[Template Base]
[Template Other Template=Base]
[Template Thing]
{
    [Ability Template=Base]
    {
        [View]
        {
            [Child]
        }
    }
}
[Game Template=Thing]
{
    [Ability Template=Other]
    {
        [View]
        {
            [Child]
            [Child]
        }
    }
}
";
    let why = rejection(retemplated).unwrap_or_default();
    assert!(
        why.starts_with("[Child] at line") && why.contains("written twice"),
        "{why}"
    );
    // Lists, children the template doesn't have, and blocks with no
    // template keep every copy.
    for (header, repeat) in [
        ("[Game Template=Widget]", "[Child]\n[Child]"),
        ("[Game Template=Widget]", "[Values]\n[values]"),
        ("[MGMapTable]", "[Prop]\n[Prop]"),
    ] {
        let text = format!("{widget}{header}\n{{\n{repeat}\n}}\n");
        assert_eq!(rejection(&text), None, "{repeat}");
    }
}
