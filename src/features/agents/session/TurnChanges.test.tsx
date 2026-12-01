import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import type { AgentTask } from "@/bindings";
import { TurnChanges } from "./TurnChanges";
const { open, refresh, state } = vi.hoisted(() => ({
  open: vi.fn(),
  refresh: vi.fn(),
  state: {
    turnChanges: new Map([
      ["a", Array.from({ length: 4 }, (_, n) => ({ path: `/repo/${n}.ts`, added: 2, removed: 1 }))],
    ]),
  },
}));
vi.mock("../store", () => ({
  useAgents: (select: (s: typeof state) => unknown) => select(state),
  refreshChanges: refresh,
}));
vi.mock("./ChangesTab", () => ({ openChangeDiff: open }));
afterEach(cleanup);
it("shows totals, expands files and opens the turn diff", () => {
  render(<TurnChanges task={{ id: "a", cwd: "/repo" } as AgentTask} />);
  expect(screen.getByText("+8")).toBeTruthy();
  expect(screen.queryByText("3.ts")).toBeNull();
  fireEvent.click(screen.getByText(/Show 1 more files/));
  fireEvent.click(screen.getByText("3.ts"));
  expect(open).toHaveBeenCalledWith(expect.objectContaining({ id: "a" }), "/repo/3.ts", "turn");
  expect(refresh).toHaveBeenCalledWith("a");
});
