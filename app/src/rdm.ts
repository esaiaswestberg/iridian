import { invoke } from '@tauri-apps/api/core'

/** The RDM devices. Matches `RdmView` in src-tauri/src/rdm.rs. */
export interface Rdm {
  /** Those that can have devices. */
  outputs: RdmOutput[]
  /** By universe and address. */
  devices: RdmDevice[]
  /** The ids of fixtures that no device was found for. */
  missing: string[]
}

export interface RdmOutput {
  name: string
  enabled: boolean
  searching: boolean
  /** How many devices that has found so far. */
  found: number
  searched: boolean
  error: string | null
}

export interface RdmDevice {
  uid: string
  universe: number
  /** Whether it has said what it is. */
  known: boolean
  manufacturer: string
  model: string
  label: string
  software: string
  /** Nothing if it has no channels. */
  address: number | null
  footprint: number
  /** The number of its mode. */
  personality: number
  personalities: { number: number; name: string; footprint: number | null }[]
  identifying: boolean
  hasLabel: boolean
  sensors: { name: string; value: number | null; unit: string; abnormal: boolean }[]
  messages: { severity: 'advisory' | 'warning' | 'error'; text: string }[]
  hours: number | null
  lampHours: number | null
  /** Whether it is being told or asked something. */
  busy: boolean
  /** What went wrong when it was last told or asked something. */
  problem: string | null
  patch: {
    /** The id of the fixture that it is, or that it could be. */
    fixture: string | null
    /** Whether nothing in the show uses its channels. */
    unpatched: boolean
    problems: { text: string; fix: [label: string, setting: RdmSetting] | null }[]
  }
}

/** Something that can be changed on a device. */
export type RdmSetting =
  | { type: 'address' | 'personality'; value: number }
  | { type: 'label'; value: string }
  | { type: 'identify'; value: boolean }

/** The devices, as far as they are known. This sends nothing. */
export function rdm() {
  return invoke<Rdm>('rdm')
}

/** Looks for devices on all outputs. This changes nothing on them. */
export function searchRdm() {
  return invoke<void>('search_rdm')
}

/** Changes something on a device. Without a setting, the device is just asked about itself again. */
export function tellRdm({ universe, uid }: RdmDevice, setting: RdmSetting | null) {
  return invoke<void>('tell_rdm', { universe, uid, setting })
}

/** Code for the devices that are not patched. */
export function rdmCode() {
  return invoke<string>('rdm_code')
}
