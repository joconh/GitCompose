use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use git_compose_domain::flags::{checkable_image, image_is_newer};

use crate::error::Result;
use crate::ports::*;

/// How long a registry answer is trusted. Registries rate-limit, and images
/// change rarely.
const ANSWER_VALID_FOR: Duration = Duration::from_secs(6 * 60 * 60);
/// A failure is asked again sooner, so a blip does not hide an update all day.
const FAILURE_VALID_FOR: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceUpdate {
    pub service: String,
    /// The image references that have a newer digest in the registry.
    pub images: Vec<String>,
}

/// What the registry said, and when. `None` is a failed question.
type Answer = (DateTime<Utc>, Option<String>);

/// Which services run an image the registry has since replaced.
pub struct ImageUpdates {
    catalog: Arc<dyn ServiceCatalog>,
    registry: Arc<dyn ImageRegistry>,
    clock: Arc<dyn Clock>,
    answers: Mutex<HashMap<String, Answer>>,
}

impl ImageUpdates {
    pub fn new(
        catalog: Arc<dyn ServiceCatalog>,
        registry: Arc<dyn ImageRegistry>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            catalog,
            registry,
            clock,
            answers: Mutex::default(),
        }
    }

    pub async fn all(&self) -> Result<Vec<ServiceUpdate>> {
        let mut updates = Vec::new();
        for service in self.catalog.list().await? {
            let images = match self.catalog.images(&service).await {
                Ok(images) => images,
                Err(error) => {
                    tracing::warn!(service = %service.name, %error, "cannot read the images");
                    continue;
                }
            };
            let mut newer = Vec::new();
            for image in images.into_iter().filter(|i| checkable_image(i)) {
                if self.is_newer(&image).await && !newer.contains(&image) {
                    newer.push(image);
                }
            }
            if !newer.is_empty() {
                updates.push(ServiceUpdate {
                    service: service.name,
                    images: newer,
                });
            }
        }
        Ok(updates)
    }

    async fn is_newer(&self, image: &str) -> bool {
        let Some(remote) = self.remote(image).await else {
            return false;
        };
        match self.registry.local_digests(image).await {
            Ok(local) => image_is_newer(&local, &remote),
            Err(error) => {
                tracing::warn!(image, %error, "cannot read the local image");
                false
            }
        }
    }

    async fn remote(&self, image: &str) -> Option<String> {
        let now = self.clock.now();
        let fresh = |(at, answer): &Answer| {
            let valid = if answer.is_some() {
                ANSWER_VALID_FOR
            } else {
                FAILURE_VALID_FOR
            };
            (now - *at).to_std().is_ok_and(|age| age < valid)
        };
        if let Some(known) = self
            .answers
            .lock()
            .expect("answers poisoned")
            .get(image)
            .filter(|known| fresh(known))
        {
            return known.1.clone();
        }
        let answer = match self.registry.remote_digest(image).await {
            Ok(digest) => Some(digest),
            Err(error) => {
                tracing::warn!(image, %error, "cannot ask the registry");
                None
            }
        };
        self.answers
            .lock()
            .expect("answers poisoned")
            .insert(image.to_string(), (now, answer.clone()));
        answer
    }
}
