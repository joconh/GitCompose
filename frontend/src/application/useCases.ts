import type { Service } from '../domain/service'
import type { DiskUsage, PruneReport, SystemStatus } from '../domain/system'
import type { ServiceGateway, SystemGateway } from './ports'

export async function syncAndRefresh(gateway: ServiceGateway): Promise<SystemStatus> {
  await gateway.sync()
  return gateway.getStatus()
}

export async function deployAndRefresh(gateway: ServiceGateway, name: string): Promise<Service[]> {
  await gateway.deploy(name)
  return gateway.listServices()
}

export async function pruneAndMeasure(
  gateway: SystemGateway,
  includeVolumes: boolean,
): Promise<{ report: PruneReport; usage: DiskUsage }> {
  const report = await gateway.prune(includeVolumes)
  return { report, usage: await gateway.getDiskUsage() }
}
