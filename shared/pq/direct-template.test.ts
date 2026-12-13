import { describe, expect, it } from "vitest";
import TEMPLATE from "../../accounts/direct/template.json" with { type: "json" };
import VECTORS from "../../accounts/test/vectors/direct-account.json" with { type: "json" };

const level = ({ verifier, initcode, keyOffset, templateHash }: (typeof VECTORS.levels)["mldsa65"]) => ({ verifier, initcode, keyOffset, templateHash });

describe("the direct account's production file", () => {
  it("holds the vector file's deploy constants, byte for byte", () => {
    const { about, ...rest } = TEMPLATE;
    expect(about).toBeTypeOf("string");
    expect(rest).toEqual({
      deployer: { address: VECTORS.deployer.address, salt: VECTORS.deployer.salt },
      deployLimit: VECTORS.deployLimit,
      levels: { mldsa65: level(VECTORS.levels.mldsa65), mldsa87: level(VECTORS.levels.mldsa87) },
    });
  });
});
