import {
  allAttributes,
  type Attribute,
  type AttributeName,
  type AttributeSource,
  type FrameContext,
  type GroupPlace,
  type SettableAttribute,
} from './attribute'
import { bridge } from './bridge'
import type { AnyFixture } from './fixture'
import { onLoaded, Source } from './frame'
import { onFixtureAdded, rig } from './rig'

/** An attribute of several fixtures at once. */
export interface GroupAttribute<In> {
  /** Sets the attribute of every fixture. A function is called for each of them. */
  set(value: In | ((frame: FrameContext) => In)): void
}

/** Some fixtures, in order. */
export interface FixtureSet<F extends AnyFixture> extends Iterable<F> {
  readonly fixtures: readonly F[]
  /**
   * Those that a function returns true for:
   *
   * ```ts
   * washes.where((fixture) => fixture.position.y > 5)
   * all.where((fixture) => fixture.has('pan')).pan.set(0)
   * ```
   */
  where<G extends F>(predicate: (fixture: F) => fixture is G): Group<G>
  where(predicate: (fixture: F) => boolean): Group<F>
}

/** Several fixtures that can be used like one. It has the attributes that all of them have. */
export type Group<F extends AnyFixture = AnyFixture> = FixtureSet<F> & GroupAttributes<F>

export type GroupAttributes<F> = [F] extends [never]
  ? unknown
  : { readonly [A in keyof F & AttributeName]: GroupAttribute<CommonInput<F[A]>> }

/** What an attribute can be set to, for all of a union of attributes. */
type CommonInput<T> = (
  T extends Attribute<infer In, unknown> ? (value: In) => void : never
) extends (value: infer In) => void
  ? In
  : never

type Member = AnyFixture | FixtureSet<AnyFixture>

type FixtureOf<M> = M extends FixtureSet<infer F> ? F : M extends AnyFixture ? M : never

/**
 * Makes a group of fixtures and other groups:
 *
 * ```ts
 * const washes = group('washes', [wash1, wash2])
 * washes.color.set('blue')
 * ```
 *
 * @param name For people. Every group needs a different one.
 */
export function group<M extends Member>(name: string, members: readonly M[]): Group<FixtureOf<M>> {
  if (typeof name !== 'string' || name === '') {
    throw new TypeError(`A group's name must be a string, not ${bridge().inspect(name)}`)
  }
  if (!Array.isArray(members)) {
    throw new TypeError(
      `The members of group '${name}' must be a list, not ${bridge().inspect(members)}`,
    )
  }
  for (const member of members as readonly unknown[]) {
    const isFixture = typeof member === 'object' && member !== null && 'toWorld' in member
    if (!isFixture && !(member instanceof Selection)) {
      throw new TypeError(
        `The members of group '${name}' must be fixtures or groups, not ${bridge().inspect(member)}`,
      )
    }
  }
  const number = bridge().declareGroup(name)
  const list = Array.from(members as readonly (AnyFixture | Selection)[])
  const flat = () => list.flatMap((m) => (m instanceof Selection ? m.fixtures : [m]))
  const live = list.some((m) => m instanceof Selection && m.live)
  const group = new Selection(`Group '${name}'`, () => inOrder(flat()), live)
  onLoaded(() => {
    for (const { id } of group.fixtures) bridge().addToGroup(number, id)
  })
  return group as unknown as Group<FixtureOf<M>>
}

/** A fixture and its place in a group. */
export interface Placed extends GroupPlace {
  readonly fixture: AnyFixture
}

/** Every fixture only once, with the places that they are in. */
export function inOrder(fixtures: readonly AnyFixture[]): Placed[] {
  const unique = [...new Set(fixtures)]
  return unique.map((fixture, index) => ({ fixture, index, count: unique.length }))
}

/** What groups are made of. It has all attributes, but the types only show those that work. */
export class Selection {
  /** For error messages. */
  readonly #what: string
  readonly #find: () => readonly Placed[]
  /** Whether fixtures that are added later may become part of it. */
  readonly live: boolean
  #places: ReadonlyMap<AnyFixture, Placed> = new Map()
  /** How many fixtures there were when that was found. */
  #known = -1

  constructor(what: string, find: () => readonly Placed[], live: boolean) {
    this.#what = what
    this.#find = find
    this.live = live
  }

  #resolve(): ReadonlyMap<AnyFixture, Placed> {
    if (this.#known !== rig.length) {
      this.#places = new Map(this.#find().map((placed) => [placed.fixture, placed]))
      this.#known = rig.length
    }
    return this.#places
  }

  get fixtures(): readonly AnyFixture[] {
    return [...this.#resolve().keys()]
  }

  [Symbol.iterator](): Iterator<AnyFixture> {
    return this.#resolve().keys()
  }

  /** A view of this with other fixtures, or in another order. */
  #view(change: (places: readonly Placed[]) => readonly Placed[]): Selection {
    return new Selection(this.#what, () => change([...this.#resolve().values()]), this.live)
  }

  where(predicate: (fixture: AnyFixture) => boolean): Selection {
    return this.#view((places) => inOrder(places.map((p) => p.fixture).filter((f) => predicate(f))))
  }

  /** @internal */
  setAttribute(name: AttributeName, value: unknown): void {
    const source: AttributeSource = new Source(value)
    const done = new Set<AnyFixture>()
    const apply = () => {
      for (const fixture of this.#resolve().keys()) {
        if (done.has(fixture)) continue
        done.add(fixture)
        if (!fixture.has(name)) {
          throw new Error(`${this.#what} has no ${name}, because fixture '${fixture.id}' has none`)
        }
        const place = () => this.#resolve().get(fixture)
        ;(fixture[name] as SettableAttribute).setAt(source, {
          get index() {
            return place()?.index ?? 0
          },
          get count() {
            return place()?.count ?? 1
          },
        })
      }
    }
    apply()
    if (this.live) onFixtureAdded(apply)
  }
}

for (const name of allAttributes) {
  Object.defineProperty(Selection.prototype, name, {
    get(this: Selection): GroupAttribute<unknown> {
      return { set: (value) => this.setAttribute(name, value) }
    },
  })
}
