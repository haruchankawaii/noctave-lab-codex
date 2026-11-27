#[derive(Clone, Copy)]
pub struct Parameter {
    pub name: &'static str,
    pub unit: &'static str,
    lo: f32,
    hi: f32,
    pub steps: i32,
    pub choices: &'static [&'static str],
}

impl Parameter {
    pub const fn continuous(name: &'static str, unit: &'static str, lo: f32, hi: f32) -> Self {
        Self {
            name,
            unit,
            lo,
            hi,
            steps: 0,
            choices: &[],
        }
    }

    pub const fn discrete(name: &'static str, choices: &'static [&'static str]) -> Self {
        let steps = choices.len() as i32 - 1;
        Self {
            choices,
            steps,
            ..Self::continuous(name, "", 0.0, steps as f32)
        }
    }

    pub const fn program(count: usize) -> Self {
        Self {
            steps: count as i32 - 1,
            ..Self::continuous("Factory Preset", "", 0.0, (count - 1) as f32)
        }
    }

    pub fn plain(self, normalized: f32) -> f32 {
        let value = normalized.clamp(0.0, 1.0) * (self.hi - self.lo) + self.lo;
        if self.steps > 0 { value.round() } else { value }
    }

    pub fn normalized(self, plain: f32) -> f32 {
        ((plain - self.lo) / (self.hi - self.lo)).clamp(0.0, 1.0)
    }

    pub fn display(self, normalized: f32) -> String {
        let plain = self.plain(normalized);
        if self.choices.is_empty() {
            let digits = match self.unit {
                "ms" if plain < 10.0 => 2,
                "dB" => 1,
                _ => 0,
            };
            format!("{plain:.digits$} {}", self.unit)
        } else {
            self.choices[plain as usize].to_owned()
        }
    }

    pub fn parse(self, value: &str) -> Option<f32> {
        let input = value.trim().to_ascii_lowercase();
        if let Some(index) = self
            .choices
            .iter()
            .position(|choice| choice.eq_ignore_ascii_case(&input))
        {
            return Some(self.normalized(index as f32));
        }
        let unit = self.unit.to_ascii_lowercase();
        let (number, scale) = match input.strip_suffix(&unit) {
            Some(number) => (number, 1.0),
            None if unit == "ms" && input.ends_with('s') => (&input[..input.len() - 1], 1_000.0),
            None => (input.as_str(), 1.0),
        };
        let value = number.trim().replace(',', ".").parse::<f32>().ok()? * scale;
        value.is_finite().then(|| self.normalized(value))
    }
}
