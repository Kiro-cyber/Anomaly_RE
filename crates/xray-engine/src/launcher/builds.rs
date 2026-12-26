//! Named mod-load-order profiles ("builds" / assemblies).

use super::ModToggle;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildProfile {
    pub name: String,
    pub mods: Vec<ModToggle>,
}

impl BuildProfile {
    pub fn default_named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            mods: Vec::new(),
        }
    }

    pub fn enabled_ids_in_order(&self) -> Vec<String> {
        self.mods
            .iter()
            .filter(|m| m.enabled)
            .map(|m| m.id.clone())
            .collect()
    }

    pub fn toggle(&mut self, id: &str) {
        let key = id.trim().to_ascii_lowercase();
        if let Some(entry) = self
            .mods
            .iter_mut()
            .find(|m| m.id.to_ascii_lowercase() == key)
        {
            entry.enabled = !entry.enabled;
        }
    }

    pub fn move_mod(&mut self, index: usize, delta: isize) -> bool {
        if self.mods.is_empty() || delta == 0 {
            return false;
        }
        let Some(new_index) = index.checked_add_signed(delta) else {
            return false;
        };
        if new_index >= self.mods.len() {
            return false;
        }
        self.mods.swap(index, new_index);
        true
    }
}

/// Create a unique build name based on `base` that does not collide with `existing`.
pub fn unique_build_name(existing: &[BuildProfile], base: &str) -> String {
    let base = {
        let trimmed = base.trim();
        if trimmed.is_empty() { "Build" } else { trimmed }
    };
    if !existing.iter().any(|b| b.name.eq_ignore_ascii_case(base)) {
        return base.to_string();
    }
    for n in 2..10_000 {
        let candidate = format!("{base} {n}");
        if !existing
            .iter()
            .any(|b| b.name.eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
    }
    format!("{base} {}", existing.len() + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reorder_and_toggle() {
        let mut build = BuildProfile {
            name: "Test".into(),
            mods: vec![
                ModToggle {
                    id: "A".into(),
                    enabled: true,
                },
                ModToggle {
                    id: "B".into(),
                    enabled: true,
                },
                ModToggle {
                    id: "C".into(),
                    enabled: false,
                },
            ],
        };
        assert!(build.move_mod(0, 1));
        assert_eq!(build.mods[0].id, "B");
        assert_eq!(build.mods[1].id, "A");
        build.toggle("C");
        assert!(build.mods[2].enabled);
        assert_eq!(
            build.enabled_ids_in_order(),
            vec!["B".to_string(), "A".to_string(), "C".to_string()]
        );
    }

    #[test]
    fn unique_names() {
        let existing = vec![BuildProfile::default_named("Default")];
        assert_eq!(unique_build_name(&existing, "Default"), "Default 2");
        assert_eq!(unique_build_name(&existing, "Immersion"), "Immersion");
    }
}
