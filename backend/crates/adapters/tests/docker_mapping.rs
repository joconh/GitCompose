use bollard::models::*;
use git_compose_adapters::docker::{runtime_container, stats_sample};
use std::collections::HashMap;

#[test]
fn maps_an_inspected_container() {
    let inspected = ContainerInspectResponse {
        id: Some("abc".into()),
        name: Some("/web-1".into()),
        state: Some(ContainerState {
            status: Some(ContainerStateStatusEnum::RUNNING),
            health: Some(Health {
                status: Some(HealthStatusEnum::HEALTHY),
                ..Default::default()
            }),
            started_at: Some("2026-01-01T00:00:00Z".into()),
            ..Default::default()
        }),
        config: Some(ContainerConfig {
            image: Some("postgres:16".into()),
            env: Some(vec!["POSTGRES_PASSWORD=a=b".into(), "EMPTY=".into()]),
            labels: Some(HashMap::from([("k".into(), "v".into())])),
            ..Default::default()
        }),
        network_settings: Some(NetworkSettings {
            ports: Some(HashMap::from([
                ("80/tcp".into(), None),
                ("443/tcp".into(), None),
            ])),
            networks: Some(HashMap::from([("net".into(), EndpointSettings::default())])),
            ..Default::default()
        }),
        mounts: Some(vec![MountPoint {
            source: Some("/h".into()),
            destination: Some("/c".into()),
            ..Default::default()
        }]),
        ..Default::default()
    };
    let c = runtime_container(inspected);
    assert_eq!(
        (c.name.as_str(), c.image.as_str()),
        ("web-1", "postgres:16")
    );
    assert_eq!(c.snapshot.state, "running");
    assert_eq!(c.snapshot.health.as_deref(), Some("healthy"));
    assert_eq!(c.env["POSTGRES_PASSWORD"], "a=b");
    assert_eq!(c.env["EMPTY"], "");
    assert_eq!(c.ports, ["443/tcp", "80/tcp"]);
    assert_eq!(c.networks, ["net"]);
    assert_eq!(c.mounts[0].destination, "/c");
    assert_eq!(c.labels["k"], "v");
}

#[test]
fn a_container_without_a_health_check_has_no_health() {
    let inspected = ContainerInspectResponse {
        state: Some(ContainerState {
            health: Some(Health {
                status: Some(HealthStatusEnum::NONE),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(runtime_container(inspected).snapshot.health, None);
}

#[test]
fn derives_cpu_percent_from_two_samples() {
    let sample = |total, system| ContainerCpuStats {
        cpu_usage: Some(ContainerCpuUsage {
            total_usage: Some(total),
            percpu_usage: Some(vec![0, 0]),
            ..Default::default()
        }),
        system_cpu_usage: Some(system),
        ..Default::default()
    };
    let stats = stats_sample(&ContainerStatsResponse {
        precpu_stats: Some(sample(100, 1000)),
        cpu_stats: Some(sample(200, 2000)),
        memory_stats: Some(ContainerMemoryStats {
            usage: Some(5),
            limit: Some(10),
            ..Default::default()
        }),
        ..Default::default()
    });
    assert_eq!(stats.cpu_percent, 20.0);
    assert_eq!((stats.memory, stats.memory_limit), (5, 10));
}

#[test]
fn missing_statistics_are_zero() {
    let stats = stats_sample(&ContainerStatsResponse::default());
    assert_eq!((stats.cpu_percent, stats.memory), (0.0, 0));
}
