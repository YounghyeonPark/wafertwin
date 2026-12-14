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

/// Maintains in the tool's next PM when it comes within the alarm's lead
/// time, else once the current job ends.
#[derive(Debug, Clone, Copy, Default)]
pub struct PredictivePm;

impl MaintenancePolicy for PredictivePm {
    fn on_alarm(&self, alarm: &AlarmContext<'_>) -> MaintenanceAction {
        match alarm.pm_in_min {
            Some(m) if m <= alarm.lead_h * 60.0 => MaintenanceAction::WithPm,
            _ => MaintenanceAction::AfterJob,
        }
    }
}

/// Minutes between the questions of [`PredictiveDefer`].
pub const DEFER_STEP_MIN: f64 = 30.0;

/// Maintains once the current job ends, but while the group's queue holds
/// more lots than it has tools up, waits (asking again every
/// [`DEFER_STEP_MIN`]) for up to half the alarm's lead time.
#[derive(Debug, Clone, Copy, Default)]
pub struct PredictiveDefer;

impl MaintenancePolicy for PredictiveDefer {
    fn on_alarm(&self, alarm: &AlarmContext<'_>) -> MaintenanceAction {
        let busy = alarm.queue_lots > alarm.tools_up;
        if busy && alarm.alarm_age_min + DEFER_STEP_MIN <= alarm.lead_h * 30.0 {
            MaintenanceAction::Defer(DEFER_STEP_MIN)
        } else {
            MaintenanceAction::AfterJob
        }
    }
}

/// Registers `predictive`, `predictive-now`, `predictive-pm` and `predictive-defer`.
pub fn register(registry: &mut Registry) {
    registry.maintenance_policies.register("predictive", |_| Ok(Box::new(Predictive)));
    registry.maintenance_policies.register("predictive-now", |_| Ok(Box::new(PredictiveNow)));
    registry.maintenance_policies.register("predictive-pm", |_| Ok(Box::new(PredictivePm)));
    registry.maintenance_policies.register("predictive-defer", |_| Ok(Box::new(PredictiveDefer)));
}
