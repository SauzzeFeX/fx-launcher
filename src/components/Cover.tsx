import { useState } from "react";
import { fileUrl, type Item } from "../lib/api";
import { hueFor, monogram } from "../lib/format";

/** Tier 1/2 artwork, else tier 3 exe icon on a tinted plate, else tier 4 monogram.
 *  `label={false}` drops the name on the plate where the name is already shown beside it;
 *  `tiny` sizes the monogram for a thumbnail. */
export default function Cover({ item, className = "", label = true, tiny = false }: { item: Item; className?: string; label?: boolean; tiny?: boolean }) {
  const [broken, setBroken] = useState<string | null>(null);
  const art = fileUrl(item.artworkPath);
  const icon = fileUrl(item.iconPath);
  const hue = hueFor(item.name);
  const plate = {
    background: `radial-gradient(120% 80% at 30% 10%, hsl(${hue} 70% 32%), hsl(${(hue + 40) % 360} 60% 12%) 70%)`,
  };

  if (art && broken !== art) {
    return (
      <img
        src={art}
        alt=""
        draggable={false}
        loading="lazy"
        decoding="async"
        onError={() => setBroken(art)}
        className={`size-full object-cover ${className}`}
      />
    );
  }

  return (
    <div className={`relative grid size-full place-items-center overflow-hidden ${className}`} style={plate}>
      {icon && broken !== icon ? (
        <img
          src={icon}
          alt=""
          draggable={false}
          onError={() => setBroken(icon)}
          className="size-[42%] object-contain drop-shadow-[0_8px_24px_rgba(0,0,0,0.5)]"
        />
      ) : (
        <span className={`font-display font-bold tracking-tight text-white/85 ${tiny ? "text-cap" : "text-[clamp(1.6rem,4vw,2.6rem)]"}`}>{monogram(item.name)}</span>
      )}
      {label && (
        <span className="absolute inset-x-0 bottom-0 line-clamp-2 bg-gradient-to-t from-black/70 to-transparent px-3 pt-8 pb-3 text-center text-small font-medium text-white/90">
          {item.name}
        </span>
      )}
    </div>
  );
}
