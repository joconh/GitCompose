//! Engine API models to application types.

use bollard::models::{ContainerInspectResponse, ContainerStatsResponse};
use git_compose_application::ports::{Mount, RuntimeContainer, StatsSample};
use git_compose_domain::container::ContainerSnapshot;
use git_compose_domain::stats::{CpuSample, cpu_percent};

pub fn runtime_container(inspected: ContainerInspectResponse) -> RuntimeContainer {
    let state = inspected.state.unwrap_or_default();
    let config = inspected.config.unwrap_or_default();
    let network = inspected.network_settings.unwrap_or_default();
    let mut ports: Vec<String> = network.ports.unwrap_or_default().into_keys().collect();
    ports.sort();
    let mut networks: Vec<String> = network.networks.unwrap_or_default().into_keys().collect();
    networks.sort();
    let health = state
        .health
        .and_then(|h| h.status)
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty() && s != "none");

    RuntimeContainer {
        id: inspected.id.unwrap_or_default(),
        name: inspected
            .name
            .unwrap_or_default()
            .trim_start_matches('/')
            .to_string(),
        image: config.image.unwrap_or_default(),
        created: inspected
            .created
            .map(|date| date.to_string())
            .unwrap_or_default(),
        ports,
        labels: config.labels.unwrap_or_default(),
        snapshot: ContainerSnapshot {
            state: state.status.map(|s| s.to_string()).unwrap_or_default(),
            health,
            started_at: state.started_at,
            exit_code: state.exit_code,
        },
        mounts: inspected
            .mounts
            .unwrap_or_default()
            .into_iter()
            .filter_map(|m| {
                Some(Mount {
                    source: m.source?,
                    destination: m.destination?,
                })
            })
            .collect(),
        env: config
            .env
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| entry.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        networks,
    }
}

pub fn stats_sample(stats: &ContainerStatsResponse) -> StatsSample {
    let cpu = stats.cpu_stats.as_ref();
    let sample = |cpu: Option<&bollard::models::ContainerCpuStats>| CpuSample {
        total: cpu
            .and_then(|c| c.cpu_usage.as_ref())
            .and_then(|u| u.total_usage)
            .unwrap_or(0),
        system: cpu.and_then(|c| c.system_cpu_usage).unwrap_or(0),
    };
    let online = cpu
        .and_then(|c| c.online_cpus)
        .filter(|n| *n > 0)
        .or_else(|| {
            let per_cpu = cpu?.cpu_usage.as_ref()?.percpu_usage.as_ref()?;
            Some(per_cpu.len() as u32)
        })
        .unwrap_or(1);
    let memory = stats.memory_stats.as_ref();
    StatsSample {
        cpu_percent: cpu_percent(sample(stats.precpu_stats.as_ref()), sample(cpu), online),
        memory: memory.and_then(|m| m.usage).unwrap_or(0),
        memory_limit: memory.and_then(|m| m.limit).unwrap_or(0),
    }
}
