// Gives an app one category: pick one the library already uses, type a new
// one, or clear it. A category is only a name on its apps, so one nobody
// uses any more is simply gone.
import { useEffect, useMemo, useState } from "react";
import Modal from "./Modal";
import { useStore } from "../lib/store";
import { appCategories } from "../lib/categories";

export default function CategoryDialog() {
  const item = useStore((s) => s.categoryFor);
  const items = useStore((s) => s.items);
  const set = useStore((s) => s.set);
  const updateItem = useStore((s) => s.updateItem);
  const [name, setName] = useState("");
  useEffect(() => setName(item?.category ?? ""), [item]);
  const existing = useMemo(() => appCategories(items), [items]);

  const close = () => set({ categoryFor: null });
  const save = (value: string | null) => {
    if (!item) return;
    close();
    void updateItem(item.id, { category: value });
  };
  const typed = name.trim();
  const unchanged = typed === (item?.category ?? "");

  return (
    <Modal
      open={!!item}
      onClose={close}
      title="Category"
      subtitle={item ? `For ${item.name}. Apps with the same category are grouped on the Apps page.` : undefined}
      width="max-w-md"
      footer={
        <>
          {item?.category && (
            <button className="btn" onClick={() => save(null)}>
              No category
            </button>
          )}
          <span className="ml-auto" />
          <button className="btn" onClick={close}>
            Cancel
          </button>
          <button className="btn btn-primary" disabled={unchanged} onClick={() => save(typed || null)}>
            Save
          </button>
        </>
      }
    >
      <form
        className="grid gap-4 px-6 py-5"
        onSubmit={(e) => {
          e.preventDefault();
          if (!unchanged) save(typed || null);
        }}
      >
        <label className="grid gap-1.5">
          <span className="text-small text-zinc-400">Name</span>
          <input
            autoFocus
            value={name}
            maxLength={24}
            onChange={(e) => setName(e.target.value)}
            placeholder="Work, Media, Capture…"
            className="glass h-10 rounded-lg px-3 text-body text-zinc-100 outline-none placeholder:text-zinc-500 focus:ring-1 focus:ring-accent-400/60"
          />
        </label>
        {existing.length > 0 && (
          <div className="grid gap-1.5">
            <span className="text-small text-zinc-400">Or pick one you use</span>
            <div className="flex flex-wrap gap-1.5">
              {existing.map(([cat]) => (
                <button
                  key={cat}
                  type="button"
                  aria-pressed={cat === item?.category}
                  onClick={() => save(cat)}
                  className={`rounded-full px-3 py-1 text-small font-medium transition-colors ${
                    cat === item?.category ? "bg-accent-400 text-zinc-950" : "bg-white/[0.05] text-zinc-300 inner-line hover:bg-white/10 hover:text-zinc-50"
                  }`}
                >
                  {cat}
                </button>
              ))}
            </div>
          </div>
        )}
      </form>
    </Modal>
  );
}
