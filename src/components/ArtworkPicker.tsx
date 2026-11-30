import { useEffect, useState } from "react";
import { motion } from "motion/react";
import { open } from "@tauri-apps/plugin-dialog";
import { Check, ImageOff, Loader2, RefreshCw, Upload } from "lucide-react";
import Modal from "./Modal";
import Cover from "./Cover";
import { api, errorText, type ArtOption, type Item } from "../lib/api";
import { useStore } from "../lib/store";

export default function ArtworkPicker() {
  const item = useStore((s) => s.artworkFor);
  const set = useStore((s) => s.set);
  const hasKey = useStore((s) => !!s.settings.steamgriddbKey);
  const toast = useStore((s) => s.toast);
  const upsert = useStore((s) => s.upsertItem);
  const [options, setOptions] = useState<ArtOption[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  useEffect(() => {
    if (!item) return;
    setOptions(null);
    setError(null);
    api
      .artworkOptions(item.id)
      .then(setOptions)
      .catch((e) => {
        setOptions([]);
        setError(errorText(e));
      });
  }, [item?.id]); // eslint-disable-line react-hooks/exhaustive-deps

  const close = () => set({ artworkFor: null });
  const apply = async (fn: () => Promise<Item>, key: string) => {
    setBusy(key);
    try {
      const updated = await fn();
      upsert(updated);
      toast("Artwork updated.", "success");
      close();
    } catch (e) {
      toast(`Couldn't set artwork: ${errorText(e)}`, "error");
    } finally {
      setBusy(null);
    }
  };

  const upload = async () => {
    if (!item) return;
    const file = await open({ title: "Choose cover art", filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp"] }] });
    if (!file || Array.isArray(file)) return;
    apply(() => api.setArtworkFile(item.id, file), "upload");
  };

  return (
    <Modal
      open={!!item}
      onClose={close}
      width="max-w-3xl"
      title="Change Artwork"
      subtitle={item?.name}
      footer={
        <>
          <button className="btn" onClick={upload} disabled={!!busy}>
            <Upload size={15} /> Upload Image
          </button>
          <button
            className="btn"
            disabled={!!busy || !item}
            onClick={() => item && apply(() => api.clearArtwork(item.id), "clear")}
            title="Use the exe icon / monogram instead"
          >
            <ImageOff size={15} /> Use Icon
          </button>
          <button
            className="btn"
            disabled={!!busy || !item}
            onClick={async () => {
              if (!item) return;
              await api.refetchArtwork(item.id).catch((e) => toast(errorText(e), "error"));
              toast("Re-fetching artwork in the background…", "info");
              close();
            }}
          >
            <RefreshCw size={15} /> Auto-fetch
          </button>
          <span className="flex-1" />
          <button className="btn" onClick={close}>
            Cancel
          </button>
        </>
      }
    >
      <div className="flex gap-6 p-6">
        {item && (
          <div className="w-36 shrink-0">
            <p className="mb-2 text-[11px] font-semibold tracking-wide text-zinc-500 uppercase">Current</p>
            <div className="aspect-[2/3] overflow-hidden rounded-lg inner-line">
              <Cover item={item} />
            </div>
          </div>
        )}
        <div className="min-w-0 flex-1">
          <p className="mb-2 text-[11px] font-semibold tracking-wide text-zinc-500 uppercase">Online covers</p>
          {options === null ? (
            <div className="flex items-center gap-2 py-10 text-sm text-zinc-400">
              <Loader2 size={16} className="animate-spin" /> Looking for covers…
            </div>
          ) : options.length === 0 ? (
            <p className="py-6 text-sm text-zinc-400">
              {error ?? "No covers found online."}
              {!hasKey && " Add a free SteamGridDB API key in Settings for many more options."}
            </p>
          ) : (
            <div className="grid grid-cols-[repeat(auto-fill,minmax(110px,1fr))] gap-3">
              {options.map((o, i) => (
                <motion.button
                  key={o.url}
                  initial={{ opacity: 0, y: 8 }}
                  animate={{ opacity: 1, y: 0, transition: { delay: Math.min(i * 0.02, 0.3) } }}
                  whileHover={{ y: -3 }}
                  disabled={!!busy}
                  onClick={() => item && apply(() => api.setArtworkUrl(item.id, o.url), o.url)}
                  className="group relative aspect-[2/3] overflow-hidden rounded-lg bg-zinc-900 inner-line"
                >
                  <img src={o.thumb} alt="" loading="lazy" referrerPolicy="no-referrer" className="size-full object-cover" />
                  <span className="absolute bottom-1 left-1 rounded bg-black/65 px-1.5 py-0.5 text-[10px] text-zinc-300">{o.source}</span>
                  <span className="absolute inset-0 grid place-items-center bg-black/50 opacity-0 transition-opacity group-hover:opacity-100">
                    {busy === o.url ? <Loader2 className="animate-spin" /> : <Check />}
                  </span>
                </motion.button>
              ))}
            </div>
          )}
          {!hasKey && options && options.length > 0 && (
            <p className="mt-4 text-[12px] text-zinc-500">Tip: a SteamGridDB API key (Settings) unlocks community covers for non-Steam games.</p>
          )}
        </div>
      </div>
    </Modal>
  );
}
