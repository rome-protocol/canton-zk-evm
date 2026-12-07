import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const publish = readFileSync(new URL("../../.github/workflows/snap-publish.yml", import.meta.url), "utf8");
const ci = readFileSync(new URL("../../.github/workflows/snap.yml", import.meta.url), "utf8");
const code = (text: string) => text.split("\n").filter((l) => !l.trim().startsWith("#")).join("\n");

describe("the publish workflow", () => {
  const w = code(publish);
  it("runs only when started by hand or by a snap-v* tag, never on a pull request", () => {
    const on = w.slice(w.indexOf("\non:"), w.indexOf("\npermissions:"));
    expect(on).toMatch(/workflow_dispatch:/);
    expect(on).toMatch(/tags: \["snap-v\*"\]/);
    expect(on).not.toMatch(/pull_request/);
    expect(on).not.toMatch(/branches:/);
    expect(w).not.toMatch(/pull_request/);
  });
  it("publishes with trusted publishing: id-token write, provenance, public access", () => {
    expect(w).toMatch(/id-token[:]\s+write\b/);
    expect(w).toMatch(/npm publish --provenance --access public/);
  });
  it("gives the identity permission to the publish job only, and the workflow read access", () => {
    expect(w.match(/id-token[:]\s+write\b/g)).toHaveLength(1);
    expect(w).toMatch(/\npermissions:\n {2}contents: read\n/);
  });
  it("holds no npm token and uses no secret", () => {
    expect(w).not.toMatch(/NPM_TOKEN|NODE_AUTH_TOKEN|_authToken|secrets\./);
    expect(w).not.toMatch(/npm (login|adduser|token)/);
  });
  it("publishes from the repository that holds the code, from main or a tag", () => {
    expect(w).toMatch(/github\.repository == 'rome-protocol\/canton-zk-evm'/);
    expect(w).toMatch(/refs\/heads\/main/);
    expect(w).toMatch(/refs\/tags\/snap-v/);
  });
  it("tests and builds first, and refuses a build that differs from the committed manifest", () => {
    expect(w.indexOf("npm test")).toBeLessThan(w.indexOf("npm publish"));
    expect(w).toMatch(/git diff --exit-code -- snap\/snap\.manifest\.json/);
  });
  it("checks that a tag names the version it publishes", () => {
    expect(w).toMatch(/snap-v\$version/);
  });
  it("uses an npm that supports trusted publishing, at a fixed version", () => {
    expect(w).toMatch(/npm install --global npm@11\.\d+\.\d+/);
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
