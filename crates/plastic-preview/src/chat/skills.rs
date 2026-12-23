#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Skill {
    Accessibility,
    BrandSafe,
    Compliance,
}

impl Skill {
    pub const ALL: [Self; 3] = [Self::Accessibility, Self::BrandSafe, Self::Compliance];

    pub fn topic(self) -> &'static str {
        match self {
            Self::Accessibility => "accessibility",
            Self::BrandSafe => "brand-safe",
            Self::Compliance => "compliance",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Accessibility => "Accessibility",
            Self::BrandSafe => "Brand safe",
            Self::Compliance => "Compliance",
        }
    }

    fn body(self) -> &'static str {
        let document = match self {
            Self::Accessibility => {
                include_str!("../../../../skills/plastic-chat/accessibility/SKILL.md")
            }
            Self::BrandSafe => include_str!("../../../../skills/plastic-chat/brand-safe/SKILL.md"),
            Self::Compliance => include_str!("../../../../skills/plastic-chat/compliance/SKILL.md"),
        };
        document
            .splitn(3, "---\n")
            .last()
            .unwrap_or(document)
            .trim()
    }
}

pub(super) fn instructions(skills: &[Skill]) -> String {
    let mut body = String::from(
        "\n\nBefore cutting a video or making a motion graphic, run plastic docs editing-principles and follow it unless the user asks for something else. \
         Lock its five lines first and run its check before you report the work done. Skip it for a small fix. \
         When making a graphic, read the installed Plastic skill's techniques/design-taste.md. \
         Follow its relative links into the same skill's design/ directory before designing. \
         Look for skills/plastic under CLAUDE_CONFIG_DIR or CODEX_HOME when set, or under \
         ~/.claude, ~/.codex, ~/.cursor, or ~/.agents. Use the built-in dataviz skill if the host provides it. \
         Otherwise use the bundled dataviz skill. Do not substitute other standalone design skills. \
         If Plastic is not installed there, run plastic skills install --dir <scratch-directory> \
         and read the same files from that directory. For every chart, run the bundled palette validator \
         as shown in design-taste.md. Render a contact sheet with plastic code check --sheet. \
         Review hierarchy, accent, contrast, density, and the purpose of each movement. Revise once before placing.",
    );
    body.extend(skills
        .iter()
        .map(|skill| {
            format!(
                "\n\nEnabled chat skill (plastic docs {}):\n{}",
                skill.topic(),
                skill.body()
            )
        })
    );
    body
}
