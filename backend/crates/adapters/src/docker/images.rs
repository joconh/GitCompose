use async_trait::async_trait;
use git_compose_application::error::Result;
use git_compose_application::ports::ImageRegistry;

use super::{DockerEngine, docker_error};

#[async_trait]
impl ImageRegistry for DockerEngine {
    async fn local_digests(&self, reference: &str) -> Result<Vec<String>> {
        let image = match self
            .docker
            .inspect_image(
                reference,
                None::<bollard::query_parameters::InspectImageOptions>,
            )
            .await
        {
            Ok(image) => image,
            // Never pulled.
            Err(error) if super::status_code(&error) == Some(404) => return Ok(Vec::new()),
            Err(error) => return Err(docker_error(error)),
        };
        Ok(image
            .repo_digests
            .unwrap_or_default()
            .iter()
            .filter_map(|d| d.split_once('@').map(|(_, digest)| digest.to_string()))
            .collect())
    }

    /// Asked of the daemon, which talks to the registry with its own
    /// credentials, so a private registry works if the daemon is logged in.
    async fn remote_digest(&self, reference: &str) -> Result<String> {
        let found = self
            .docker
            .inspect_registry_image(reference, None)
            .await
            .map_err(docker_error)?;
        found.descriptor.digest.ok_or_else(|| {
            git_compose_application::error::Error::External("the registry gave no digest".into())
        })
    }
}
