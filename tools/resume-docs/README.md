# Resume templates

`src/vendor/resume-docs.js` is the Resume Builder document engine (templates, pagination, fonts) bundled for Career Agent.
Template designs come from Reactive Resume (MIT), RenderCV (MIT), Awesome HTML Resume Templates (MIT), Jake Gutierrez's
resume (MIT) and Resume 26 originals; fonts are under the SIL OFL or their own free licences. See the Resume Builder
repository's THIRD_PARTY_NOTICES for the full list.

Rebuild from a Resume Builder checkout:

1. Copy `runtime-ca-entry.ts` to `mobile/src/document/runtime/ca-entry.ts` and `ca-entry.ts` to the repo root.
2. `esbuild mobile/src/document/runtime/ca-entry.ts --bundle --format=iife --global-name=ResumeRenderer --minify --target=safari16 --jsx=transform --outfile=out/ca-renderer.txt`
3. `esbuild ca-entry.ts --bundle --format=esm --minify --jsx=transform --loader:.txt=text --outfile=out/resume-docs.js`
4. Copy `out/resume-docs.js` here; copy the fonts it requests into `public/resume-fonts/`.

`runtime-ca-entry.ts` differs from the upstream renderer in one way: with `fit` it lays the resume out on a slightly
larger page and zooms it down until it fits on one page, and it posts the page count to the parent frame.
