import { useEffect, useState } from "react";
import { minervaCall } from "@/platform/minerva";
import { tx } from "@/platform/i18n";
import { Button, Input, T } from "@/ui";
import styles from "./Settings.module.css";

export function RunLimits() {
  const [draft, setDraft] = useState("");
  const [saved, setSaved] = useState<number>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const value = Number(draft);
  const valid = draft !== "" && Number.isInteger(value) && value >= 0 && value <= 0xffffffff;

  useEffect(() => {
    let active = true;
    void minervaCall<number>("settings.stepLimit")
      .then((limit) => {
        if (!active) return;
        setSaved(limit);
        setDraft(String(limit));
      })
      .catch(() => {
        if (active) setError(tx("Could not load the Minerva step limit."));
      });
    return () => {
      active = false;
    };
  }, []);

  const save = async () => {
    setSaving(true);
    setError("");
    try {
      const limit = await minervaCall<number>("settings.setStepLimit", { limit: value });
      setSaved(limit);
      setDraft(String(limit));
    } catch {
      setError(tx("Could not save the Minerva step limit."));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className={styles.body}>
      <div className={styles.runLimit}>
        <label>
          <T>Minerva steps per run</T>
          <Input
            type="number"
            min={0}
            max={0xffffffff}
            step={1}
            value={draft}
            disabled={saved === undefined || saving}
            onChange={(event) => setDraft(event.target.value)}
          />
        </label>
        <Button
          size="small"
          disabled={saved === undefined || saving || !valid || value === saved}
          onClick={() => void save()}
        >
          <T>Save step limit</T>
        </Button>
      </div>
      <p>
        <T>Applies to new runs across Minerva providers. 0 removes the model-call limit.</T>
      </p>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
