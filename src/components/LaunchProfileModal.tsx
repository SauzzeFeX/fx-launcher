import { useEffect, useState } from "react";
import { Monitor, Zap } from "lucide-react";
import Modal from "./Modal";
import { Toggle } from "./ui";
import { SOURCE_LABELS } from "../lib/format";
import { useStore } from "../lib/store";
import { api, errorText, type FsoState, type Item, type Kind } from "../lib/api";

const FSO_DETAIL =
  "A Windows setting, the same as the box in the game's Properties. Microsoft says the default is as good or better for most games. Try this only if this older game (DirectX 9 or 11, in true fullscreen) stutters or feels laggy, then compare a check before and after. Does nothing for DirectX 12 games. Changes right away.";

/** Fullscreen optimizations: a Windows setting, so it changes right away, not on Save. */
function Fullscreen({ item }: { item: Item }) {
  const toast = useStore((s) => s.toast);
  const [st, setSt] = useState<FsoState | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    setSt(null);
    api.gameFsoState(item.id).then(setSt, () => setSt(null));
  }, [item.id]);
  if (!st) return null;
  const icon = <Monitor size={16} className="text-zinc-400" />;
  const note = (text: string) => (
    <div className="flex items-start gap-3 rounded-xl bg-white/[0.03] p-4 inner-line">
      <span className="mt-0.5">{icon}</span>
      <span className="flex-1">
        <span className="block text-lead font-medium text-zinc-100">Turn off fullscreen optimizations</span>
        <span className="mt-0.5 block text-small text-zinc-400">{text}</span>
      </span>
    </div>
  );
  if (!st.eligible) return note("FX doesn't know this game's program file.");
  if (st.off && !st.byFx) return note("Already off in Windows (not by FX). Change it in the game's Properties.");
  const flip = async (off: boolean) => {
    if (busy) return;
    setBusy(true);
    try {
      setSt(await api.gameFsoSet(item.id, off));
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setBusy(false);
    }
  };
  return <Toggle checked={st.off} onChange={flip} icon={icon} label="Turn off fullscreen optimizations" detail={FSO_DETAIL} />;
}

export default function LaunchProfileModal() {
  const item = useStore((s) => s.profileFor);
  const set = useStore((s) => s.set);
  const updateItem = useStore((s) => s.updateItem);
  const [name, setName] = useState("");
  const [args, setArgs] = useState("");
  const [workingDir, setWorkingDir] = useState("");
  const [kind, setKind] = useState<Kind>("game");
  const [optimize, setOptimize] = useState(false);

  useEffect(() => {
    if (!item) return;
    setName(item.name);
    setArgs(item.args ?? "");
    setWorkingDir(item.workingDir ?? "");
    setKind(item.kind);
    setOptimize(item.optimizeOnLaunch);
  }, [item]);

  const close = () => set({ profileFor: null });
  const usesUri = !!item?.launchUri;

  const save = async () => {
    if (!item) return;
    await updateItem(item.id, {
      name: name.trim() || item.name,
      kind,
      args: usesUri ? undefined : args.trim() || null,
      workingDir: usesUri ? undefined : workingDir.trim() || null,
      optimizeOnLaunch: optimize,
    });
    close();
  };

  return (
    <Modal
      open={!!item}
      onClose={close}
      title="Launch Profile"
      subtitle={item ? `${SOURCE_LABELS[item.source] ?? item.source} · ${item.launchUri ?? item.path ?? ""}` : undefined}
      footer={
        <>
          <span className="flex-1" />
          <button className="btn" onClick={close}>
            Cancel
          </button>
          <button className="btn btn-primary" onClick={save}>
            Save
          </button>
        </>
      }
    >
      <div className="grid gap-5 p-6">
        <label className="grid gap-1.5">
          <span className="text-small font-medium text-zinc-400">Display name</span>
          <input className="field" value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <div className="grid gap-1.5">
          <span className="text-small font-medium text-zinc-400">Type</span>
          <div className="flex gap-2">
            {(["game", "app"] as Kind[]).map((k) => (
              <button key={k} onClick={() => setKind(k)} className={`btn ${kind === k ? "!bg-white/15 text-zinc-50" : ""}`}>
                {k === "game" ? "Game" : "App"}
              </button>
            ))}
          </div>
        </div>
        <label className="grid gap-1.5">
          <span className="text-small font-medium text-zinc-400">Launch arguments</span>
          <input
            className="field font-mono text-body disabled:opacity-50"
            value={args}
            disabled={usesUri}
            placeholder={usesUri ? "Launched through its store client" : "-dx12 -novid"}
            onChange={(e) => setArgs(e.target.value)}
          />
        </label>
        <label className="grid gap-1.5">
          <span className="text-small font-medium text-zinc-400">Working directory</span>
          <input
            className="field font-mono text-body disabled:opacity-50"
            value={workingDir}
            disabled={usesUri}
            placeholder="Defaults to the program's folder"
            onChange={(e) => setWorkingDir(e.target.value)}
          />
        </label>

        <Toggle
          checked={optimize}
          onChange={setOptimize}
          icon={<Zap size={16} className="text-accent2-300" />}
          label="Game boost"
          detail="While this game plays: High Performance power plan (if turned on under Performance, Game boost) and your before/after commands. Everything is put back when it closes."
        />
        {item && kind === "game" && <Fullscreen item={item} />}
      </div>
    </Modal>
  );
}
