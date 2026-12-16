use std::collections::HashMap;

use async_trait::async_trait;
use bollard::query_parameters::{
    DataUsageOptions, ListContainersOptionsBuilder, ListImagesOptions, ListVolumesOptions,
    PruneBuildOptions, PruneContainersOptions, PruneImagesOptionsBuilder, PruneNetworksOptions,
    PruneVolumesOptions,
};
use git_compose_application::error::Result;
use git_compose_application::ports::SystemMaintenance;
use git_compose_domain::system::{DiskUsage, PruneReport, ResourceUsage};

use super::{DockerEngine, docker_error};

fn natural(value: Option<i64>) -> u64 {
    value.and_then(|v| u64::try_from(v).ok()).unwrap_or(0)
}

fn count<T>(items: &Option<Vec<T>>) -> u64 {
    items.as_ref().map_or(0, |i| i.len() as u64)
}

impl DockerEngine {
    /// Older engines do not report the summaries `df` is read from, so they
    /// are rebuilt from the listings. Volume sizes are then unknown.
    async fn disk_usage_from_listings(&self) -> Result<DiskUsage> {
        let images = self
            .docker
            .list_images(None::<ListImagesOptions>)
            .await
            .map_err(docker_error)?;
        let options = ListContainersOptionsBuilder::new()
            .all(true)
            .size(true)
            .build();
        let containers = self
            .docker
            .list_containers(Some(options))
            .await
            .map_err(docker_error)?;
        let volumes = self
            .docker
            .list_volumes(None::<ListVolumesOptions>)
            .await
            .map_err(docker_error)?;
        Ok(DiskUsage {
            images: ResourceUsage {
                count: images.len() as u64,
                bytes: images.iter().map(|i| natural(Some(i.size))).sum(),
            },
            containers: ResourceUsage {
                count: containers.len() as u64,
                bytes: containers.iter().map(|c| natural(c.size_rw)).sum(),
            },
            volumes: ResourceUsage {
                count: count(&volumes.volumes),
                bytes: 0,
            },
        })
    }
}

#[async_trait]
impl SystemMaintenance for DockerEngine {
    async fn disk_usage(&self) -> Result<DiskUsage> {
        let usage = self
            .docker
            .df(None::<DataUsageOptions>)
            .await
            .map_err(docker_error)?;
        let (Some(images), Some(containers), Some(volumes)) =
            (usage.image_usage, usage.container_usage, usage.volume_usage)
        else {
            return self.disk_usage_from_listings().await;
        };
        Ok(DiskUsage {
            images: ResourceUsage {
                count: natural(images.total_count),
                bytes: natural(images.total_size),
            },
            containers: ResourceUsage {
                count: natural(containers.total_count),
                bytes: natural(containers.total_size),
            },
            volumes: ResourceUsage {
                count: natural(volumes.total_count),
                bytes: natural(volumes.total_size),
            },
        })
    }

    async fn prune(&self, include_volumes: bool) -> Result<PruneReport> {
        let containers = self
            .docker
            .prune_containers(None::<PruneContainersOptions>)
            .await
            .map_err(docker_error)?;
        let networks = self
            .docker
            .prune_networks(None::<PruneNetworksOptions>)
            .await
            .map_err(docker_error)?;
        let mut report = PruneReport {
            deleted_containers: count(&containers.containers_deleted),
            containers_reclaimed: natural(containers.space_reclaimed),
            deleted_networks: count(&networks.networks_deleted),
            ..PruneReport::default()
        };
        if include_volumes {
            let volumes = self
                .docker
                .prune_volumes(None::<PruneVolumesOptions>)
                .await
                .map_err(docker_error)?;
            report.deleted_volumes = count(&volumes.volumes_deleted);
            report.volumes_reclaimed = natural(volumes.space_reclaimed);
        }
        // Every unused image, not only dangling ones.
        let filters = HashMap::from([("dangling", vec!["false"])]);
        let options = PruneImagesOptionsBuilder::new().filters(&filters).build();
        let images = self
            .docker
            .prune_images(Some(options))
            .await
            .map_err(docker_error)?;
        report.deleted_images = count(&images.images_deleted);
        report.images_reclaimed = natural(images.space_reclaimed);

        // Not every engine offers a build cache.
        match self.docker.prune_build(None::<PruneBuildOptions>).await {
            Ok(cache) => report.build_cache_reclaimed = natural(cache.space_reclaimed),
            Err(error) => tracing::warn!(%error, "could not prune the build cache"),
        }
        Ok(report)
    }
}
