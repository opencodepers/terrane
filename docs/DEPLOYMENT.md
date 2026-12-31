# Deployment channels

Terrane Web is published as a static site. Two channels exist and they never
write to the same place:

- **Stable:** `main` served at <https://opencodepers.github.io/terrane/> by
  `.github/workflows/pages.yml`. That workflow is unchanged and still owns the
  single GitHub Pages deployment of this repository.
- **Preview:** a separate artifact built by `.github/workflows/preview.yml`
  from an approved change. It never runs on push to `main` and never deploys to
  GitHub Pages, so the stable site is untouched.

## Preview channel

`preview.yml` builds a folder with this shape:

```
preview/
  index.html        preview page: "not stable" banner, build metadata, stable
                    link, trigger, commit, build time, app version, file
                    count/size, links to ./app/index.html and the stable site,
                    and why this is a folder and not a second Pages site
  build-info.json   measured metadata and SHA-256 of the app wasm
  app/...           the browser app built from the approved ref
```

How it is made:

1. `.github/workflows/preview.yml` runs only for approved changes: a
   maintainer adds the `preview` label to a pull request, or starts the
   workflow by hand with `workflow_dispatch` and a `ref` input (branch, tag or
   commit).
2. It builds the WebAssembly core and `web/dist` with the same commands as the
   stable build, then runs `node web/scripts/check-spectrum2.mjs`.
3. `node web/scripts/build-preview.mjs` copies `web/dist` into
   `web/dist-preview/preview/app`, writes `preview/index.html` and
   `preview/build-info.json`, checks that `web/dist` has the same file hashes
   before and after, and fails if anything in the stable folder changed.
4. The workflow uploads the `preview/` folder as artifact
   `terrane-preview-<run id>` (kept 14 days) and writes the ref, commit,
   artifact name and stable URL to the run summary. It does not deploy to
   Pages.

How to open a preview:

- Download the `terrane-preview-<run id>` artifact from the workflow run.
- Unzip it and open `preview/index.html` in a browser. The page links to
  `preview/app/index.html`, which is the preview app. Serve the unzipped folder
  with any static file server if a browser blocks local file fetches for the
  wasm module.

Local check of the preview folder:

```
node web/scripts/build-web.mjs
PREVIEW_REF=local-test PREVIEW_SHA=$(git rev-parse --short HEAD) \
  node web/scripts/build-preview.mjs
```

This writes `web/dist-preview/preview/` and leaves `web/dist` untouched.

## What each channel is for

- Stable: the public app served at `https://opencodepers.github.io/terrane/`.
  It changes only from `main` through `pages.yml`.
- Preview: an approved change that is not on `main` yet, or a release
  candidate. Anyone can download the artifact and open the preview page; the
  page says "PREVIEW BUILD — this is not the stable Terrane Web release." at
  the top and links to the stable app.

A preview artifact is a static snapshot, not a long-lived URL. If a public
preview URL is needed later, host the unzipped `preview/` folder on a separate
static host or a separate repository; do not point the stable Pages site at it.
