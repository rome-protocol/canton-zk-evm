import { emitSnapKeyringEvent, handleKeyringRequest, MethodNotSupportedError } from "@metamask/keyring-snap-sdk";
import type { OnKeyringRequestHandler } from "@metamask/snaps-sdk";
import { DialogType, SnapError } from "@metamask/snaps-sdk";
import { Bold, Box, Copyable, Heading, Text } from "@metamask/snaps-sdk/jsx";
import { makeChain } from "./chain.ts";
import { EMPTY_STATE, PqKeyring, type State } from "./keyring.ts";

// Methods a dapp (the companion page) may call, by origin; MetaMask's own origin is "metamask". Export is never offered, an update is refused by the keyring, and the account can only be removed from MetaMask.
const DAPP_METHODS = new Set(["keyring_listAccounts", "keyring_getAccount", "keyring_createAccount", "keyring_filterAccountChains"]);

const phraseWords = (phrase: string) => phrase.split(" ").map((w, i) => `${i + 1}. ${w}`).join("   ");

const keyring = new PqKeyring({
  chain: makeChain(),
  async load(): Promise<State> {
    const s = (await snap.request({ method: "snap_manageState", params: { operation: "get" } })) as unknown as State | null;
    return s ?? EMPTY_STATE;
  },
  async save(state) {
    await snap.request({ method: "snap_manageState", params: { operation: "update", newState: state as never } });
  },
  async showNewPhrase(phrase) {
    const ok = await snap.request({
      method: "snap_dialog",
      params: {
        type: DialogType.Confirmation,
        content: (
          <Box>
            <Heading>New Ostia post-quantum account</Heading>
            <Text>These 24 words are the only way back to this account. They are shown once and are not stored in readable form. Write them down and keep them offline.</Text>
            <Copyable value={phraseWords(phrase)} sensitive />
            <Text><Bold>Approve</Bold> only when you have written them down. Reject to cancel: nothing is created.</Text>
          </Box>
        ),
      },
    });
    return ok === true;
  },
  async askPhrase() {
    const answer = await snap.request({
      method: "snap_dialog",
      params: {
        type: DialogType.Prompt,
        content: (
          <Box>
            <Heading>Import an Ostia post-quantum account</Heading>
            <Text>Type the 24 words, separated by spaces. They stay inside this Snap.</Text>
          </Box>
        ),
        placeholder: "24 words",
      },
    });
    return typeof answer === "string" ? answer : null;
  },
  async confirmRemove(address) {
    const ok = await snap.request({
      method: "snap_dialog",
      params: {
        type: DialogType.Confirmation,
        content: (
          <Box>
            <Heading>Remove this account from the Snap?</Heading>
            <Text>{address}</Text>
            <Text>The Snap will forget the key. The account stays on the chain, and its 24 words restore it. Without them it cannot be used again.</Text>
            <Text>MetaMask drops the account from its list in any case. If you Reject here, the key stays in the Snap, and importing the same 24 words lists the account again.</Text>
          </Box>
        ),
      },
    });
    return ok === true;
  },
  randomBytes: (n) => crypto.getRandomValues(new Uint8Array(n)),
  async emit(event, data) {
    await emitSnapKeyringEvent(snap, event, data as never);
  },
});

export const onKeyringRequest: OnKeyringRequestHandler = async ({ origin, request }) => {
  if (origin !== "metamask" && !DAPP_METHODS.has(request.method)) throw new MethodNotSupportedError(request.method);
  try {
    return (await handleKeyringRequest(keyring, request)) ?? null;
  } catch (error) {
    // Say why: MetaMask shows a SnapError's message, and hides any other error's.
    if (error instanceof SnapError || error instanceof MethodNotSupportedError) throw error;
    throw new SnapError(error instanceof Error ? error.message : String(error));
  }
};
