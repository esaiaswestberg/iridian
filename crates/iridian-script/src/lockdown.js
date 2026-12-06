// Runs after the SDK has loaded and before any project code, to take away what only the SDK may use.
for (const name of ['Deno', '__bootstrap', '__infra', '__iridian']) delete globalThis[name]
