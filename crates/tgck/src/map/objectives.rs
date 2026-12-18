//! OBJECTIVES, laid out as [`rmp.ksy`] specifies.
//!
//! [`rmp.ksy`]: ../../../../docs/formats/rmp.ksy

use super::{SectionCodec, SectionName};
use crate::{Context, Cursor, Result, Writer};

/// The OBJECTIVES section, the `objectives` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct Objectives {
    pub objectives: Vec<Objective>,
    pub next_number: u32,
}

/// An `objective` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct Objective {
    pub name: String,
    pub text: String,
    /// In a saved game, the text `text` stood for.
    pub text_shown: Option<String>,
    pub primary: bool,
}

impl SectionCodec for Objectives {
    const SECTION: SectionName = SectionName::Objectives;
    const IN_SAVE: bool = true;

    fn parse(data: &[u8], ctx: Context) -> Result<Self> {
        Cursor::whole_in(data, "OBJECTIVES", ctx, |cur| {
            let objectives = cur.list(|cur| {
                cur.expect("objective version", 0)?;
                let name = cur.string()?;
                let text = cur.string()?;
                Ok(Objective {
                    name,
                    text_shown: cur.shown(&text)?,
                    text,
                    primary: cur.bool("objective primary")?,
                })
            })?;
            let next_number = cur.u32()?;
            Ok(Objectives {
                objectives,
                next_number,
            })
        })
    }

    fn to_bytes(&self, ctx: Context) -> Result<Vec<u8>> {
        let mut w = Writer::new_in(ctx);
        w.list("objectives", &self.objectives, |w, objective| {
            w.u32(0);
            w.string(&objective.name)?;
            w.string(&objective.text)?;
            w.shown(&objective.text, objective.text_shown.as_deref())?;
            w.bool(objective.primary);
            Ok(())
        })?;
        w.u32(self.next_number);
        Ok(w.buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn objective(n: u32, primary: bool) -> Objective {
        let name = format!("objective_{n}");
        Objective {
            text: name.clone(),
            text_shown: None,
            name,
            primary,
        }
    }

    #[test]
    fn round_trips() {
        for objectives in [
            Objectives {
                objectives: Vec::new(),
                next_number: 0,
            },
            Objectives {
                objectives: vec![objective(0, true), objective(3, false)],
                next_number: 5,
            },
        ] {
            let bytes = objectives.to_bytes(Context::default()).unwrap();
            assert_eq!(
                Objectives::parse(&bytes, Context::saved(false)).unwrap(),
                objectives
            );
        }
    }

    #[test]
    fn lays_out_objectives() {
        let objectives = Objectives {
            objectives: vec![objective(2, false)],
            next_number: 3,
        };
        let mut want = Writer::default();
        want.u32(1);
        want.u32(0);
        want.string("objective_2").unwrap();
        want.string("objective_2").unwrap();
        want.u8(0);
        want.u32(3);
        assert_eq!(objectives.to_bytes(Context::default()).unwrap(), want.buf);
    }

    #[test]
    fn refuses_unknown_versions_and_trailing_bytes() {
        let mut bytes = Objectives {
            objectives: vec![objective(0, true)],
            next_number: 1,
        }
        .to_bytes(Context::default())
        .unwrap();
        bytes.push(0);
        assert!(Objectives::parse(&bytes, Context::saved(false)).is_err());
        bytes.pop();
        bytes[4] = 1;
        assert!(Objectives::parse(&bytes, Context::saved(false)).is_err());
    }
}
