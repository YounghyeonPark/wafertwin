//! Built-in maintenance policies (ADR 0007). Add your own by registering a
//! [`MaintenancePolicy`] in `Registry::maintenance_policies` and naming it in
//! `Scenario::maintenance_policy`.

use wafertwin_core::Registry;
use wafertwin_core::plugins::{AlarmContext, MaintenanceAction, MaintenancePolicy};

/// Maintains after every condition alarm, once the current job ends.
#[derive(Debug, Clone, Copy, Default)]
pub struct Predictive;

impl MaintenancePolicy for Predictive {
    fn on_alarm(&self, _: &AlarmContext<'_>) -> MaintenanceAction {
        MaintenanceAction::AfterJob
    }
}

/// Maintains at once after every condition alarm, pausing the current job.
#[derive(Debug, Clone, Copy, Default)]
pub struct PredictiveNow;

impl MaintenancePolicy for PredictiveNow {
    fn on_alarm(&self, _: &AlarmContext<'_>) -> MaintenanceAction {
        MaintenanceAction::Now
    }
}

/// Registers `predictive` and `predictive-now`.
pub fn register(registry: &mut Registry) {
    registry.maintenance_policies.register("predictive", |_| Ok(Box::new(Predictive)));
    registry.maintenance_policies.register("predictive-now", |_| Ok(Box::new(PredictiveNow)));
}
