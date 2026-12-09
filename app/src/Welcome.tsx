import { chooseProject, newProject, openProject, useCore } from './core'

/** Shown while no project is open. */
export function Welcome() {
  const recent = useCore((core) => core.recent)
  return (
    <div className="welcome">
      <h1>Iridian</h1>
      <div className="actions">
        <button type="button" className="primary" onClick={newProject}>
          New project…
        </button>
        <button type="button" onClick={chooseProject}>
          Open project…
        </button>
      </div>
      {recent.length > 0 && (
        <section>
          <h2>Recent</h2>
          {recent.map((path) => (
            <button key={path} type="button" onClick={() => openProject(path)}>
              <span>{path.split('/').at(-1)}</span>
              <span className="path">{path}</span>
            </button>
          ))}
        </section>
      )}
    </div>
  )
}
