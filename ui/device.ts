export type Device = {
  id: string
  name: string
  kind: string
  source: string
  status: 'live' | 'connected' | 'unknown' | 'offline' | 'unsupported' | 'timeout'
  level: number | null
  charging: boolean
  charge: string | null
  precision: string | null
  estimated: boolean
  low: boolean
  report: {
    history: {value: string; at: number} | null
    system: number | null
    detail: string | null
  }
  caption: string
  value: string
  explain: string
}
export type Snapshot = {
  devices: Device[]
  busy: boolean
  startup: boolean
  alerts: boolean
  failed: boolean
  updated: number
  version: string
  localProfiles?: number | null
}
