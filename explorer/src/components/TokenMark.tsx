import { useState, type ReactNode } from "react";
import { OstiaMark } from "./OstiaMark.tsx";

/** The path the server gives the Ostia logo; the gas coin draws it as the inline mark, with nothing to fetch. */
export const OSTIA_LOGO = "/logos/ostia.png";

/**
 * A token's logo: the image the server named (a path on this site), at a fixed size so the row does not move while it loads. It is decoration: the token's name is always beside it.
 * Where there is no logo, or the image does not load, `fallback` is drawn in its place (nothing, by default, or an empty slot of the same size with `reserve`, for a list where some rows have a logo and the names should still line up).
 */
export function TokenMark({ logo, size = 16, className = "tmark", fallback = null, reserve = false }: { logo?: string | null; size?: number; className?: string; fallback?: ReactNode; reserve?: boolean }) {
  const [failed, setFailed] = useState<string | null>(null);
  if (!logo || failed === logo) return <>{fallback ?? (reserve ? <span className="tmark-slot" aria-hidden="true" style={{ width: size, height: size }} /> : null)}</>;
  return <img className={className} src={logo} width={size} height={size} alt="" aria-hidden="true" decoding="async" onError={() => setFailed(logo)} />;
}

/** The mark of the chain's gas coin, drawn beside its symbol where an amount or a balance shows it: nothing unless the server names a logo for it. */
export function CoinMark({ logo, size = 14 }: { logo?: string | null; size?: number }) {
  if (!logo) return null;
  return (
    <span className="cmark" aria-hidden="true" style={{ width: size, height: size }}>
      {logo === OSTIA_LOGO ? <OstiaMark /> : <TokenMark logo={logo} size={size} className="tmark" />}
    </span>
  );
}

/** The gas coin's symbol with its mark in front, kept on one line. */
export function CoinSymbol({ coin, small = false }: { coin: { symbol: string; logo?: string | null }; small?: boolean }) {
  const symbol = <bdi>{coin.symbol}</bdi>;
  return coin.logo ? <span className="csym"><CoinMark logo={coin.logo} />{small ? <small>{symbol}</small> : symbol}</span> : small ? <small>{symbol}</small> : symbol;
}
