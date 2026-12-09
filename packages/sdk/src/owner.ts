import { bridge, type Owner } from './bridge'

/** What owners are known by, for as long as they are the same objects. */
const ownerNumbers = new WeakMap<Owner, number>()

/** A number that is the same for owners that are equal. */
export function ownerNumber(owner: Owner): number {
  let number = ownerNumbers.get(owner)
  if (number === undefined) ownerNumbers.set(owner, (number = bridge().owner(owner)))
  return number
}
