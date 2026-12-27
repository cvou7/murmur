# Murmur's website

The front page and docs pages for GitHub Pages.

- Build: `npm ci && npm run build` in this folder, then open `dist/index.html`.
- Front page: edit `index.src.html`. The `{{…}}` parts are filled in by `build.mjs`.
- Docs pages: edit the files in `../docs` and `../CHANGELOG.md`, not this folder. Versions marked "not released" are left off What's new.
- Pictures: replace the file in `img/` under the same name. App pictures are 2000x1250 WebP.
- Every cover shown must be under a free license and listed in `credits.json`.
- Publishing: the **Website** workflow, started by hand. It does nothing until GitHub Pages is set to "GitHub Actions" in the repository's settings.
