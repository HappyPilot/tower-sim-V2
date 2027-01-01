//! Explicit 100% Second Wind Blast policy. Partial target selection is unsupported.
//! Damage/kill mutation lives beside the existing Nuke lifecycle in Battle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub activations: u64,
    pub kills: u64,
    pub hp_removed: f64,
}
impl Metrics {
    pub fn valid(self, second_winds: u64, total_kills: u64) -> bool {
        self.activations == second_winds
            && self.kills <= total_kills
            && self.hp_removed.is_finite()
            && self.hp_removed >= 0.
    }
    pub fn json(self) -> String {
        format!("{{\"policy\":\"author-qualified-all-current-live-before-retaliation\",\"fraction\":1,\"activations\":{},\"kills\":{},\"hp_removed\":{}}}", self.activations, self.kills, self.hp_removed)
    }
}
