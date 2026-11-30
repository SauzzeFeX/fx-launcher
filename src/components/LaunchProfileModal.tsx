import { useEffect, useState } from "react";
import { Zap } from "lucide-react";
import Modal from "./Modal";
import { SOURCE_LABELS } from "../lib/format";
import { useStore } from "../lib/store";
import type { Kind } from "../lib/api";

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
          <span className="text-[12px] font-medium text-zinc-400">Display name</span>
          <input className="field" value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <div className="grid gap-1.5">
          <span className="text-[12px] font-medium text-zinc-400">Type</span>
          <div className="flex gap-2">
            {(["game", "app"] as Kind[]).map((k) => (
              <button key={k} onClick={() => setKind(k)} className={`btn ${kind === k ? "!bg-white/15 text-zinc-50" : ""}`}>
                {k === "game" ? "Game" : "App"}
              </button>
            ))}
          </div>
        </div>
        <label className="grid gap-1.5">
          <span className="text-[12px] font-medium text-zinc-400">Launch arguments</span>
          <input
            className="field font-mono text-[13px] disabled:opacity-50"
            value={args}
            disabled={usesUri}
            placeholder={usesUri ? "Launched through its store client" : "-dx12 -novid"}
            onChange={(e) => setArgs(e.target.value)}
          />
        </label>
        <label className="grid gap-1.5">
          <span className="text-[12px] font-medium text-zinc-400">Working directory</span>
          <input
            className="field font-mono text-[13px] disabled:opacity-50"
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
          label="Run Optimizer on Launch & Auto-Revert on Exit"
          detail="Applies the System Scan & Optimizer actions before this item starts and undoes them when it closes."
        />
      </div>
    </Modal>
  );
}

export function Toggle({
  checked,
  onChange,
  label,
  detail,
  icon,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label: string;
  detail?: string;
  icon?: React.ReactNode;
}) {
  return (
    <button
      role="switch"
      aria-checked={checked}
      onClick={() => onChange(!checked)}
      className="flex w-full items-start gap-3 rounded-xl bg-white/[0.03] p-4 text-left inner-line hover:bg-white/[0.05]"
    >
      {icon && <span className="mt-0.5">{icon}</span>}
      <span className="flex-1">
        <span className="block text-[13.5px] font-medium text-zinc-100">{label}</span>
        {detail && <span className="mt-0.5 block text-[12px] text-zinc-400">{detail}</span>}
      </span>
      <span className={`relative mt-0.5 h-5 w-9 shrink-0 rounded-full transition-colors ${checked ? "bg-accent-400" : "bg-zinc-700"}`}>
        <span className={`absolute top-0.5 size-4 rounded-full bg-white shadow transition-[left] duration-200 ${checked ? "left-[18px]" : "left-0.5"}`} />
      </span>
    </button>
  );
}
