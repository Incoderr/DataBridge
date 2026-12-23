## Development

When starting the dev server, use background mode:

```
astro dev --background
```

Manage the background server with `astro dev stop`, `astro dev status`, and `astro dev logs`.

## Languages

The page is one template, `src/pages/[...lang].astro`, built once per language:
English at `/`, the others at `/ru/`, `/de/`, `/es/`, `/fr/`, `/pt-br/`,
`/zh-cn/`, `/ja/` (the same set as the repository's README files).

- Text lives in `src/i18n/<locale>.ts`. A new string goes into `en.ts` and every
  other file: the build fails on a missing or unknown key.
- A new language is a new file plus a row in `locales` (`src/i18n/index.ts`).
- Labels inside the app mock-ups (`app.*`) repeat the app's own
  `../locales/<locale>.yml`; keep them the same.
- Public Sans is Latin only, so Russian, Chinese and Japanese pages use system
  fonts (`src/styles/global.css`).

`src/icons` and `public/fonts` are copies of files in `../assets`.

## Documentation

Full documentation: https://docs.astro.build

Consult these guides before working on related tasks:

- [Adding pages, dynamic routes, or middleware](https://docs.astro.build/en/guides/routing/)
- [Working with Astro components](https://docs.astro.build/en/basics/astro-components/)
- [Using React, Vue, Svelte, or other framework components](https://docs.astro.build/en/guides/framework-components/)
- [Adding or managing content](https://docs.astro.build/en/guides/content-collections/)
- [Adding styles or using Tailwind](https://docs.astro.build/en/guides/styling/)
- [Supporting multiple languages](https://docs.astro.build/en/guides/internationalization/)
