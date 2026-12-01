import { Heart } from "lucide-react";
import type { PublicSlot } from "../api/types";
import type { PlayerTheme } from "../config";
import { cardThemeProps } from "../game/cardTheme";

/** Famille de couleur selon la valeur : négatif, zéro, faible, moyen, élevé. */
export function valueTone(value: number): string {
  if (value < 0) return "tone-negative";
  if (value === 0) return "tone-zero";
  if (value <= 4) return "tone-low";
  if (value <= 8) return "tone-mid";
  return "tone-high";
}

/** Taille d'une carte. */
export type CardSize = "sm" | "md" | "lg";

interface Props {
  slot: PublicSlot;
  size?: CardSize;
  /** Thème du joueur (`game/cardTheme.ts`) : dos et face colorés, avec un cœur à la place de la marque. */
  theme?: PlayerTheme | null;
}

/** Carte en relief (CSS 3D, dessin original) : le dos et la face visible. La retourner, c'est faire pivoter l'ensemble
 * de 180° (classe `is-up`). La valeur est toujours écrite en chiffres : la couleur n'est qu'un repère en plus. La face
 * a pour `key` sa valeur : une carte visible remplacée par une autre rejoue son animation d'apparition. La face
 * d'une carte d'un joueur thématisé prend aussi les couleurs du thème. */
export function Card3D({ slot, size = "md", theme = null }: Props) {
  const themed = cardThemeProps(theme);
  const faceUp = slot.kind === "Visible";
  return (
    <span className={`card3d card3d-${size}${faceUp ? " is-up" : ""}`} aria-hidden="true">
      <span className="card3d-inner">
        <span className={`card3d-face card3d-back${themed.className}`} style={themed.style}>
          <span className="card-orbit" />
          {theme !== null ? <Heart className="card-heart" /> : <span className="card-star">S</span>}
        </span>
        {faceUp ? (
          <span
            key={slot.value}
            className={`card3d-face card3d-front ${valueTone(slot.value)}${themed.className}`}
            style={themed.style}
          >
            <span className="card-corner card-corner-top">{slot.value}</span>
            <span className="card-value">{slot.value}</span>
            <span className="card-corner card-corner-bottom">{slot.value}</span>
          </span>
        ) : (
          <span className="card3d-face card3d-front card3d-blank" />
        )}
      </span>
    </span>
  );
}

/** Carte isolée (pioche, défausse, carte en main) : `null` = face cachée. */
export function ValueCard({ value, size = "lg" }: { value: number | null; size?: CardSize }) {
  return <Card3D slot={value === null ? { kind: "Hidden" } : { kind: "Visible", value }} size={size} />;
}
