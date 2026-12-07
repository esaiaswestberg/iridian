import { allAttributes, type AttributeName, type Attributes } from './attribute'
import { bridge } from './bridge'
import type { FixtureDefinition, ModeOf } from './definition'
import type { AnyFixture, Fixture } from './fixture'
import { inOrder, Selection, type Group } from './group'
import { rig } from './rig'

/** What fixtures must be like to be selected. All of it has to be true. */
export interface Query<A extends AttributeName = AttributeName> {
  /** The id of a fixture, or several. */
  id?: string | readonly string[]
  /** A tag that they have, or several. */
  tag?: string | readonly string[]
  /** What type of fixture they are. */
  type?: FixtureDefinition
  /** An attribute that they have, or several. */
  has?: A | readonly A[]
  /** Where they are, in metres. */
  region?: {
    x?: readonly [min: number, max: number]
    y?: readonly [min: number, max: number]
    z?: readonly [min: number, max: number]
  }
  /** Whether to select the cells of fixtures that have some, rather than the fixtures. */
  cells?: boolean
}

/** A fixture of a type, in any of its modes. */
type FixtureOfType<D extends FixtureDefinition> = {
  [M in ModeOf<D>]: Fixture<D, M>
}[ModeOf<D>]

/**
 * Selects fixtures by what they are like. The result can be used like a group:
 *
 * ```ts
 * select({ tag: 'upstage', has: 'dimmer' }).dimmer.set(0.5)
 * ```
 *
 * It has the attributes that are asked for. Fixtures that are added later are selected, too.
 */
export function select<D extends FixtureDefinition, A extends AttributeName = never>(
  query: Query<A> & { type: D; cells?: false },
): Group<Extract<FixtureOfType<D>, Record<A, unknown>>>
export function select<A extends AttributeName = never>(
  query: Query<A>,
): Group<AnyFixture & Pick<Attributes, A>>
export function select(query: Query): unknown {
  const { id, tag, type, has, region, cells = false, ...rest } = query
  for (const key in rest) throw new Error(`Fixtures cannot be selected by '${key}'`)
  const ids = list(id, 'id')
  const tags = list(tag, 'tag')
  const attributes = list(has, 'attribute') as readonly AttributeName[]
  for (const name of attributes) {
    if (!allAttributes.includes(name)) throw new Error(`There is no attribute '${name}'`)
  }
  const axes = Object.entries(region ?? {}) as ['x' | 'y' | 'z', [number, number]][]
  for (const [axis, range] of axes) {
    const valid = Array.isArray(range) && range.length === 2 && range.every(isNumber)
    if (!'xyz'.includes(axis) || !valid) {
      throw new TypeError(
        `A region must be like { x: [0, 5] }, with x, y and z, not ${bridge().inspect(region)}`,
      )
    }
  }
  const matches = (fixture: AnyFixture) =>
    (id === undefined || ids.includes(fixture.id)) &&
    tags.every((tag) => fixture.tags.includes(tag)) &&
    (type === undefined || fixture.definition === type) &&
    attributes.every((name) => fixture.has(name)) &&
    axes.every(([axis, [min, max]]) => {
      const at = fixture.position[axis]
      return at >= min && at <= max
    })
  const all = () => (cells ? rig.flatMap((f) => (f.cells.length > 0 ? f.cells : [f])) : rig)
  return new Selection('This selection', () => inOrder(all().filter(matches)), true)
}

function list(input: string | readonly string[] | undefined, what: string): readonly string[] {
  if (input === undefined) return []
  const items = typeof input === 'string' ? [input] : input
  if (!Array.isArray(items) || !items.every((item) => typeof item === 'string')) {
    throw new TypeError(
      `Fixtures are selected by a ${what} or a list of them, not ${bridge().inspect(input)}`,
    )
  }
  return items
}

const isNumber = (value: unknown) => typeof value === 'number' && !Number.isNaN(value)
