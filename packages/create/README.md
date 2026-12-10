# @iridian-dmx/create

Makes a new project for [Iridian](https://github.com/esaiaswestberg/iridian), a DMX lighting app for macOS in which your show is code.

```bash
npx @iridian-dmx/create my-show
```

Then, in Iridian, choose **File → Open Project…** and select `my-show`. Change `src/main.ts` in your editor and save, and Iridian runs it at once.

It works with other package managers too, such as `pnpm create @iridian-dmx my-show`, and installs with the one that ran it.

## Options

```
npx @iridian-dmx/create [folder] [--no-install]
```

- `folder`: where to make the project, `my-show` if left out. It has to be empty or new.
- `--no-install`: makes the project without installing its packages. Run `npm install` in it later.

## What you get

```
my-show/
├── iridian.json     the project: its name, and outputs to 127.0.0.1 only
├── package.json     @iridian-dmx/sdk and @iridian-dmx/fixtures-generic, for your editor
├── tsconfig.json
├── .gitignore
└── src/
    └── main.ts      one dimmer, at 50%
```

The outputs send Art-Net and sACN to your own computer, so nothing reaches your lights until you change them.

The packages are only for your editor, which can then complete and check your code: Iridian has its own copy and runs the show without them. Iridian itself is not on npm; [download it](https://github.com/esaiaswestberg/iridian/releases/latest) from GitHub. You can also make a project in the app with **File → New Project…**.

## Documentation

- [Getting started](https://github.com/esaiaswestberg/iridian/blob/main/docs/guide/getting-started.md)
- [Project structure](https://github.com/esaiaswestberg/iridian/blob/main/docs/guide/project-structure.md)

## Licence

MIT.
