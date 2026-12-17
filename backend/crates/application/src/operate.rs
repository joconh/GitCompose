use std::sync::Arc;

use crate::error::Result;
use crate::ports::*;

/// Starts, stops and restarts containers on someone's request, and remembers
/// which ones were stopped on purpose.
pub struct ContainerOperator {
    control: Arc<dyn ContainerControl>,
    stops: Arc<dyn UserStops>,
}

impl ContainerOperator {
    pub fn new(control: Arc<dyn ContainerControl>, stops: Arc<dyn UserStops>) -> Self {
        Self { control, stops }
    }

    pub async fn act(&self, container_id: &str, action: ContainerAction) -> Result<()> {
        self.control.perform(container_id, action).await?;
        match action {
            ContainerAction::Stop => self.stops.mark(container_id).await,
            ContainerAction::Start | ContainerAction::Restart => {
                self.stops.clear(container_id).await
            }
        }
    }
}
