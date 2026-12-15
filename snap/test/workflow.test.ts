import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const publish = readFileSync(new URL("../../.github/workflows/snap-publish.yml", import.meta.url), "utf8");
const ci = readFileSync(new URL("../../.github/workflows/snap.yml", import.meta.url), "utf8");
const readme = readFileSync(new URL("../README.md", import.meta.url), "utf8");
const code = (text: string) => text.split("\n").filter((l) => !l.trim().startsWith("#")).join("\n");

describe("the publish workflow", () => {
  const w = code(publish);
  it("runs only when started by hand, never on a push, a tag or a pull request", () => {
    const on = w.slice(w.indexOf("\non:"), w.indexOf("\npermissions:"));
    expect(on).toMatch(/workflow_dispatch:/);
    expect(on).not.toMatch(/push:|tags:|branches:|pull_request|schedule:|workflow_run|release:/);
    expect(w).not.toMatch(/pull_request/);
  });
  it("runs in a named GitHub environment, which npm's trusted publisher names too", () => {
    const job = w.slice(w.indexOf("\njobs:"));
    expect(job).toMatch(/\n {4}environment: npm-publish\n/);
    expect(readme).toMatch(/Environment name `npm-publish`/);
    expect(readme).not.toMatch(/Environment name empty/);
  });
  it("publishes with trusted publishing: id-token write, provenance, public access", () => {
    expect(w).toMatch(/id-token[:]\s+write\b/);
    expect(w).toMatch(/npm@11\.\d+\.\d+ publish --provenance --access public/);
  });
  it("gives the identity permission to the publish job only, and the workflow read access", () => {
    expect(w.match(/id-token[:]\s+write\b/g)).toHaveLength(1);
    expect(w).toMatch(/\npermissions:\n {2}contents: read\n/);
  });
  it("holds no npm token and uses no secret", () => {
    expect(w).not.toMatch(/NPM_TOKEN|NODE_AUTH_TOKEN|_authToken|secrets\./);
    expect(w).not.toMatch(/npm (login|adduser|token)/);
  });
  it("publishes from the repository that holds the code, from main only", () => {
    expect(w).toMatch(/github\.repository == 'rome-protocol\/canton-zk-evm'/);
    expect(w).toMatch(/github\.ref == 'refs\/heads\/main'/);
    expect(w).not.toMatch(/refs\/tags/);
  });
  it("tests and builds first, and refuses a build that differs from the committed manifest", () => {
    expect(w.indexOf("npm test")).toBeLessThan(w.indexOf(" publish --provenance"));
    expect(w).toMatch(/git diff --exit-code -- snap\/snap\.manifest\.json/);
  });
  it("checks the manifest names the version it publishes", () => {
    expect(w).toMatch(/snap\.manifest\.json/);
    expect(w).not.toMatch(/snap-v/);
  });
  it("uses an npm that supports trusted publishing, at a fixed version, without a global install", () => {
    // The runner's global npm folder is not writable, so a global install fails (EACCES).
    expect(w).toMatch(/npx --yes npm@11\.\d+\.\d+ publish --provenance/);
    expect(w).not.toMatch(/npm install --global/);
  });
  it("takes one input, the npm dist-tag, with the options latest and next and the default latest", () => {
    const on = w.slice(w.indexOf("\non:"), w.indexOf("\npermissions:"));
    expect(on).toBe(
      "\non:\n  workflow_dispatch:\n    inputs:\n      dist_tag:\n        description: npm dist-tag to publish under (latest is what npm install gets; next is not installed by default)\n        type: choice\n        default: latest\n        options:\n          - latest\n          - next\n",
    );
  });
  it("passes the dist-tag through an environment variable, never into the shell script", () => {
    const step = w.slice(w.indexOf("- name: Publish to npm"));
    expect(step).toMatch(/\n {8}env:\n {10}DIST_TAG: \$\{\{ inputs\.dist_tag \}\}\n/);
    // The input is read in one place only, the env entry; the scripts never contain the expression.
    expect(w.match(/inputs\.dist_tag/g)).toHaveLength(1);
  });
  it("a latest run publishes with the old line, byte for byte, and only a next run adds --tag", () => {
    const step = w.slice(w.indexOf("- name: Publish to npm"));
    const lines = step.split("\n");
    // The line the workflow had before the input existed: no --tag, so npm's own checks for a prerelease and for a version at or below the highest release stay on.
    const old = "npx --yes npm@11.6.2 publish --provenance --access public --ignore-scripts";
    expect(lines.filter((l) => l.trim() === old)).toHaveLength(1);
    expect(lines.filter((l) => l.includes(" publish "))).toEqual([
      "            " + old + ' --tag "$DIST_TAG"',
      "            " + old,
    ]);
    expect(step).toMatch(/if \[ "\$DIST_TAG" = "next" \]; then\n {12}npx --yes npm@11\.6\.2 publish [^\n]* --tag "\$DIST_TAG"\n {8}\s*else\n {12}npx --yes npm@11\.6\.2 publish --provenance --access public --ignore-scripts\n {8}\s*fi\n?$/);
    expect(w).not.toMatch(/--tag latest/);
  });
  it("is explained in the README: 0.4.0 under next, latest moved by the owner after MetaMask allowlists it", () => {
    expect(readme).toMatch(/0\.4\.0 is published with `dist_tag` `next`/);
    expect(readme).toMatch(/after MetaMask allowlists 0\.4\.0, `latest` moves to 0\.4\.0: the package owner, signed in with two-factor authentication, runs `npm dist-tag add ostia-pq-snap@0\.4\.0 latest`/);
    expect(readme).toMatch(/cannot run `npm dist-tag`/);
    expect(readme).not.toMatch(/the next version is published with `latest`/);
    expect(readme).not.toMatch(/`npm:ostia-pq-snap` get the version under `latest`/);
    expect(readme).toMatch(/`npm install` gets the version under `latest`; MetaMask reads no dist-tag and picks by the requested range \(hence `\^0\.3\.0`\)/);
  });
  it("pins the checkout action by commit, as the other workflows do", () => {
    expect(w).toMatch(/actions\/checkout@[0-9a-f]{40}/);
  });
});

describe("the Snap's test workflow", () => {
  it("runs the sandbox tests and checks the manifest is as built, and watches the publish workflow", () => {
    expect(ci).toMatch(/npm run test:snap/);
    expect(ci).toMatch(/git diff --exit-code -- snap\/snap\.manifest\.json/);
    expect(ci).toMatch(/snap-publish\.yml/);
  });
  it("never publishes", () => {
    expect(ci).not.toMatch(/npm publish/);
    expect(ci).not.toMatch(/id-token/);
  });
});
