// The Warehouse window (#688), laid out like the plugin library's Browse (the "gallery" design): categories as tabs,
// search, and each pack's models as cards with a picture, the size, a size picker and Insert. Logic in warehouse.ts.
import { useEffect, useMemo, useRef, useState } from "react";
import { Icons } from "./icons";
import { useLocale } from "./locale";
import { Sheet, SheetHead } from "./sheet";
import { usePicture } from "./usepicture";
import { DEFAULT_VARIANT, fetchModel, loadWarehouse, pictureOf, sizeText, visiblePacks, type Warehouse, type WarehouseModel } from "./warehouse";

function Card({ m, units, busy, onInsert }: { m: WarehouseModel; units: string; busy: boolean; onInsert: (m: WarehouseModel, variant: string) => void }) {
  const { t } = useLocale();
  const [variant, setVariant] = useState(m.variants[0].id);
  const v = m.variants.find((x) => x.id === variant) ?? m.variants[0];
  const card = useRef<HTMLElement>(null);
  // the picture is asked for only when the card is near the screen
  const src = usePicture(card, `${m.id}#${v.id}`, () => pictureOf(m.id, v.id));
  const label = (id: string) => (id === DEFAULT_VARIANT ? t("wh.standard") : id.replace(/-/g, " "));
  return (
    <article ref={card} className="lib-card wh-card" data-testid={`wh-card-${m.id}`}>
      {src ? (
        <img className="lib-thumb wh-thumb" src={src} alt="" />
      ) : (
        <span className="lib-thumb wh-thumb plain">
          <Icons.cube />
        </span>
      )}
      <div className="lib-card-body">
        <h3 title={m.description || undefined}>{m.name}</h3>
        {m.by && (
          <span className="muted small" data-testid={`wh-by-${m.id}`}>
            {t("wh.by").replace("{name}", () => m.by ?? "")}
          </span>
        )}
        <span className="muted small" data-testid={`wh-size-${m.id}`}>
          {sizeText(v.size, units)}
        </span>
        {m.variants.length > 1 && (
          <div className="lib-chips wh-sizes" role="group" aria-label={t("wh.sizes")}>
            {m.variants.map((x) => (
              <button key={x.id} className={`lib-chip${x.id === v.id ? " on" : ""}`} aria-pressed={x.id === v.id} data-testid={`wh-variant-${m.id}-${x.id}`} onClick={() => setVariant(x.id)}>
                {label(x.id)}
              </button>
            ))}
          </div>
        )}
        <div className="lib-card-foot">
          <span className="lib-tags">{m.tags.slice(0, 2).join(" · ")}</span>
          <button className="btn small primary" disabled={busy} data-testid={`wh-insert-${m.id}`} onClick={() => onInsert(m, v.id)}>
            {t("wh.insert")}
          </button>
        </div>
      </div>
    </article>
  );
}

/** Browse the warehouse; Insert fetches the model (checked against the site's fingerprint) and hands its path to `onInsert`. */
export function WarehouseDialog({ units, onInsert, onShare, onClose, onToast }: { units: string; /** offer a model of one's own (not everywhere) */ onShare?: () => void; onInsert: (path: string, name: string) => void; onClose: () => void; onToast: (text: string, bad?: boolean) => void }) {
  const { t } = useLocale();
  const [wh, setWh] = useState<Warehouse | null>(null);
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const load = () => void loadWarehouse().then(setWh);
  useEffect(load, []);
  const cats = wh?.categories ?? [];
  const shown = useMemo(() => visiblePacks(cats, category, query), [cats, category, query]);
  const pick = (id: string | null, tab: HTMLElement) => {
    setCategory(id);
    // a tab at the edge of a row that scrolls comes fully into view
    tab.scrollIntoView({ inline: "nearest", block: "nearest" });
  };
  const insert = async (m: WarehouseModel, variant: string) => {
    setBusy(true);
    try {
      const r = await fetchModel(m.id, variant);
      if ("error" in r) return onToast(t("wh.cantGet").replace("{name}", () => m.name), true);
      onInsert(r.path, m.name);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Sheet onClose={onClose} label={t("wh.title")} className="warehouse-dlg">
      <SheetHead title={t("wh.title")} note={t("wh.note")} />
      <nav className="lib-tabs" role="tablist">
        {[null, ...cats].map((c) => (
          <button key={c?.id ?? "all"} role="tab" aria-selected={category === (c?.id ?? null)} className={category === (c?.id ?? null) ? "on" : ""} data-testid={`wh-cat-${c?.id ?? "all"}`} onClick={(ev) => pick(c?.id ?? null, ev.currentTarget)}>
            {c?.name ?? t("lib.all")}
          </button>
        ))}
      </nav>
      <div className="lib-body" data-testid="wh-body">
        {!wh ? (
          <div className="lib-empty muted">{t("wh.loading")}</div>
        ) : (
          <>
            {(wh.offline || wh.error) && (
              <div className="lib-offline small" role="status" data-testid="wh-offline">
                {cats.length ? t("wh.offline") : t("wh.unreachable")}
                <button className="btn small ghost" onClick={() => (setWh(null), load())}>
                  {t("lib.retry")}
                </button>
              </div>
            )}
            {cats.length > 0 && (
              <div className="lib-bar">
                <label className="lib-search">
                  <Icons.search />
                  <input value={query} onChange={(ev) => setQuery(ev.target.value)} placeholder={t("wh.search")} aria-label={t("wh.search")} data-testid="wh-search" autoFocus />
                </label>
                {onShare && (
                  <button className="btn small" data-testid="wh-share" onClick={onShare}>
                    {t("menu.shareModel")}
                  </button>
                )}
              </div>
            )}
            {shown.map(({ category: c, pack, models }) => (
              <section key={`${c.id}/${pack.id}`} className="wh-pack" data-testid={`wh-pack-${pack.id}`}>
                <h3>
                  {pack.name}
                  {!category && <span className="muted small"> · {c.name}</span>}
                </h3>
                <div className="lib-grid">
                  {models.map((m) => (
                    <Card key={m.id} m={m} units={units} busy={busy} onInsert={(x, v) => void insert(x, v)} />
                  ))}
                </div>
              </section>
            ))}
            {cats.length > 0 && !shown.length && <div className="lib-empty muted">{t("wh.none")}</div>}
          </>
        )}
      </div>
    </Sheet>
  );
}
