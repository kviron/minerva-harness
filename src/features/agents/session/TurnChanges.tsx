import type { AgentTask } from "@/bindings";
import { useEffect, useState } from "react";
import { Button, T } from "@/ui";
import { useTx } from "@/platform/i18n";
import { refreshChanges, useAgents } from "../store";
import { openChangeDiff } from "./ChangesTab";
import styles from "../Session.module.css";

/** The latest completed turn uses its own baseline, excluding earlier workspace edits. */
export function TurnChanges({ task }: { task: AgentTask }) {
  const changes = useAgents((s) => s.turnChanges.get(task.id));
  const [expanded, setExpanded] = useState(false);
  const tx = useTx();
  useEffect(() => {
    void refreshChanges(task.id);
  }, [task.id]);
  if (!changes?.length) return null;
  const added = changes.reduce((n, file) => n + file.added, 0);
  const removed = changes.reduce((n, file) => n + file.removed, 0);
  return (
    <section className={styles.turnChanges} aria-label={tx("Changed files")}>
      <div className={styles.turnChangesHeader}>
        <strong>{tx("{count} changed files").replace("{count}", String(changes.length))}</strong>
        <span>
          <span className={styles.added}>+{added}</span> <span className={styles.removed}>−{removed}</span>
        </span>
        <Button size="small" onClick={() => void openChangeDiff(task, changes[0]!.path, "turn")}>
          <T>View changes</T>
        </Button>
      </div>
      {(expanded ? changes : changes.slice(0, 3)).map((file) => (
        <button
          key={file.path}
          className={styles.turnChangeFile}
          title={file.path}
          onClick={() => void openChangeDiff(task, file.path, "turn")}
        >
          <span>{file.path.startsWith(task.cwd + "/") ? file.path.slice(task.cwd.length + 1) : file.path}</span>
          <span>
            <span className={styles.added}>+{file.added}</span> <span className={styles.removed}>−{file.removed}</span>
          </span>
        </button>
      ))}
      {changes.length > 3 && (
        <Button size="small" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
          {expanded ? tx("Show less") : tx("Show {count} more files").replace("{count}", String(changes.length - 3))}
        </Button>
      )}
    </section>
  );
}
