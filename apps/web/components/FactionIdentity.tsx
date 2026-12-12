import Image from "next/image";
import { factionInfo, type Faction } from "../lib/factions";

export function Crest({ faction, size = 32 }: { faction: Faction; size?: number }) {
  return <Image src={`/factions/${faction}.webp`} width={size} height={size} alt={factionInfo(faction).name} className="identity-crest" unoptimized />;
}
