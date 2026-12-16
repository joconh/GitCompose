#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResourceUsage {
    pub count: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiskUsage {
    pub images: ResourceUsage,
    pub containers: ResourceUsage,
    pub volumes: ResourceUsage,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PruneReport {
    pub deleted_containers: u64,
    pub deleted_networks: u64,
    pub deleted_volumes: u64,
    pub deleted_images: u64,
    pub containers_reclaimed: u64,
    pub networks_reclaimed: u64,
    pub volumes_reclaimed: u64,
    pub images_reclaimed: u64,
    pub build_cache_reclaimed: u64,
}

impl PruneReport {
    pub fn total_reclaimed(&self) -> u64 {
        self.containers_reclaimed
            + self.networks_reclaimed
            + self.volumes_reclaimed
            + self.images_reclaimed
            + self.build_cache_reclaimed
    }
}
