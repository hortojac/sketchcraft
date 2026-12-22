// A model saved by a newer SketchCraft opens read-only (the engine refuses to change or save it, see
// core/src/format.rs). This bar says so for as long as it stays that way: a toast would be gone in seconds.
import { useLocale } from "./locale";

// The scene already carries these reasons. Polling "info" builds world bounds for every instance and
// can enqueue more work than the desktop command queue can drain between render passes.
export function ReadOnlyBanner({ why }: { why?: string[] | null }) {
  const { t } = useLocale();
  if (!why) return null;
  return (
    <div className="readonly-bar" role="status" data-testid="read-only-notice" title={why.join("; ")}>
      {t("readonly.notice")}
    </div>
  );
}
