//! Explicit author-qualified ES radial displacement, not a hostile-flight model.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub activations: u64,
    pub moved: u64,
    pub attack_cancellations: u64,
    pub ray_charge_resets: u64,
    pub drain_interruptions: u64,
    pub total_distance: f64,
}
impl Metrics {
    pub fn valid(self, shield_saves: u64) -> bool {
        self.activations == shield_saves
            && self.attack_cancellations <= self.moved
            && self.ray_charge_resets <= self.attack_cancellations
            && self.drain_interruptions <= self.moved
            && self.total_distance.is_finite()
            && self.total_distance >= 0.
    }
    pub fn json(self) -> String {
        format!("{{\"policy\":\"author-qualified-radial-after-retaliation\",\"hostile_projectile_flight\":\"not-modeled\",\"activations\":{},\"moved\":{},\"attack_cancellations\":{},\"ray_charge_resets\":{},\"drain_interruptions\":{},\"total_distance\":{}}}", self.activations, self.moved, self.attack_cancellations, self.ray_charge_resets, self.drain_interruptions, self.total_distance)
    }
}
