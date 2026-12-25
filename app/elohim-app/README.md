# Run the Elohim Angular app

From the repository root, install the workspace dependencies once with
`pnpm install`. Then start the development server.

```bash
cd app/elohim-app
npm start
```

Wait for Angular to print its local URL, normally `http://localhost:4200/`.
Open it in a browser. Edit a component and save it to see the page reload.
The first start builds the storage client, fetches fonts and prepares the
service worker and WebAssembly files before Angular starts.

If the page loads but data is missing, inspect the failed request in your
browser. The development server forwards requests according to
`proxy.conf.mjs`. Check the destination there before starting a backend.
For a local Doorway, run `just dev start` from the repository root and
compare its printed address with the proxy target.

## Choose the environment

Run the remaining commands from `app/elohim-app`. To see the environment
badge in the protocol toolbar, stop the development server and run
`npm run start:staging`. The browser still opens locally. The staging
client points to the shared alpha Doorway, so check the target before
making changes through the app.

Angular selects files in `src/environments/` through `angular.json`.
Development uses `environment.ts` and staging uses `environment.staging.ts`.
Both read their settings directly from the selected file.

The production build uses `environment.prod.ts`. In production,
`src/app/services/config.service.ts` fetches `/assets/config.json`.
Check the deployed file and its ConfigMap if a deployment shows the wrong
environment. The file can set `environment`, `gitHash` and `logLevel`
(`debug`, `info`, `warn` or `error`). If the request fails, the service
uses the production label, error logging and the build's commit identifier.

## Generate a component and build

The project began with Angular CLI 19.2.15. Use the workspace CLI for
the current set of generators. Replace `component-name` with your name.

```bash
pnpm exec ng generate --help
pnpm exec ng generate component component-name
```

Run `pnpm exec ng build` for the optimized production build. Look for
the output in `dist/elohim-app/`. The [Angular CLI reference](https://angular.dev/tools/cli)
describes the generator and build options.

## Run tests

The unit tests use [Vitest](https://vitest.dev/) with `@analogjs/vitest-angular`.
Choose the command that fits your change.

| Task | Command |
| --- | --- |
| Run the suite once | `pnpm test` |
| Collect coverage | `pnpm run test:coverage` |
| Match test paths containing `my-service` | `pnpm exec vitest run --config vite.config.ts "my-service"` |
| Watch for changes | `pnpm exec vitest --config vite.config.ts` |

For end-to-end tests, check the destination and fixture requirements in
`genesis/a2o` before running `pnpm run e2e`. That script changes into
the shared test workspace and runs Cucumber scenarios tagged `@e2e`.
Starting Angular locally does not select the test destination.
