// @vitest-environment jsdom
import { screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiError, getStatus, search } from "./api.ts";
import { fakeApi, renderApp, reply, route, status, tick } from "./test-utils.tsx";

afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });

const SENTENCE = "Ostia is paused for a few minutes. Nothing is lost. Try again shortly.";
const paused = () => reply({ paused: true, error: SENTENCE }, 503);
const answer = (code: number, body: unknown) => vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify(body), { status: code })));

describe("a paused answer in the API client", () => {
  it("is an error that says paused, with the server's sentence, for a 503 with paused: true", async () => {
    answer(503, { paused: true, error: SENTENCE });
    const e = await getStatus().catch((x: unknown) => x);
    expect(e).toBeInstanceOf(ApiError);
    expect(e).toMatchObject({ status: 503, paused: true, message: SENTENCE });
  });

  it("is not a status, even though a 503 status is read as one: the paused body has no chain in it", async () => {
    answer(503, { paused: true, error: SENTENCE });
    await expect(getStatus()).rejects.toMatchObject({ paused: true });
  });

  it("is told apart from every other failure: a 503 status, a 502 and an unreadable answer are not paused", async () => {
    answer(503, status({ ok: false, problems: ["block 3: the hashes differ"] }));
    expect(await getStatus()).toMatchObject({ ok: false });
    answer(502, { error: "The explorer cannot read the chain right now." });
    await expect(getStatus()).rejects.toMatchObject({ paused: false });
    answer(503, { paused: false, error: "x" });
    await expect(getStatus()).rejects.toMatchObject({ paused: false });
    answer(502, { paused: true, error: SENTENCE });
    await expect(getStatus()).rejects.toMatchObject({ paused: false });
    vi.stubGlobal("fetch", vi.fn(async () => { throw new TypeError("failed"); }));
    await expect(getStatus()).rejects.toMatchObject({ paused: false, status: 0 });
  });

  it("reaches a page's own read too, so a search that meets the pause raises it", async () => {
    answer(503, { paused: true, error: SENTENCE });
    await expect(search("3")).rejects.toMatchObject({ paused: true });
  });

  it("says the same sentence when the server's body carries none", async () => {
    answer(503, { paused: true });
    await expect(getStatus()).rejects.toMatchObject({ paused: true, message: SENTENCE });
  });
});

describe("the paused banner", () => {
  it.each(["/", "/blocks", "/faucet", "/docs/api"])("is at the top of %s, with the one sentence, while the API answers paused", async (path) => {
    fakeApi(route({ status: paused }));
    const { container } = renderApp(path);
    await waitFor(() => expect(container.querySelector(".page > .notice")).not.toBeNull());
    // The page itself may say the same words in its own card; the banner is the one at the top, above the bar and the header.
    const first = container.querySelector(".page")!.firstElementChild!;
    expect(first).toHaveClass("notice");
    expect(first).toHaveTextContent(SENTENCE);
    expect(first).toHaveAttribute("role", "status");
    expect(container.querySelectorAll(".notice")).toHaveLength(1);
  });

  it("is not shown while the API answers, nor when it fails some other way", async () => {
    fakeApi(route({ status: () => reply({ error: "The explorer cannot read the chain right now." }, 502) }));
    const { container } = renderApp("/");
    await screen.findAllByText("The explorer cannot read the chain right now.");
    expect(container.querySelector(".notice")).toBeNull();
    expect(screen.queryByText(/Ostia is paused/)).toBeNull();
  });

  it("goes away by itself when the API answers again, and comes back when it pauses again", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"] });
    let now: "up" | "paused" = "up";
    fakeApi(route({ status: () => (now === "paused" ? paused() : reply(status())) }));
    const { container } = renderApp("/");
    await tick(0);
    expect(container.querySelector(".notice")).toBeNull();
    now = "paused";
    await tick(2000);
    await waitFor(() => expect(container.querySelector(".notice")).toHaveTextContent(SENTENCE));
    now = "up";
    await tick(2000);
    await waitFor(() => expect(container.querySelector(".notice")).toBeNull());
  });

  it("draws the server's sentence as text", async () => {
    const evil = `<img src=x onerror="alert(1)"> paused`;
    fakeApi(route({ status: () => reply({ paused: true, error: evil }, 503) }));
    const { container } = renderApp("/");
    await waitFor(() => expect(container.querySelector(".notice")).toHaveTextContent(evil));
    expect(container.querySelector("img")).toBeNull();
  });
});
