import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { MinervaSettings } from "./Settings";

const rpc = vi.hoisted(() => vi.fn());
vi.mock("@/platform/minerva", () => ({ minervaCall: rpc }));

beforeEach(() => {
  rpc.mockReset();
  rpc.mockImplementation(async (method: string) => {
    if (method === "usage.list") return [];
    if (method === "settings.stepLimit") return 0;
    if (method === "providers.list" || method === "providers.save") return [];
    if (method === "codex.status") return { state: "signed-out" };
    if (method === "providers.known")
      return [
        {
          id: "deepseek",
          name: "DeepSeek",
          baseUrl: "https://api.deepseek.com",
          protocol: "openai-chat",
          models: ["deepseek-chat"],
          envVar: "DEEPSEEK_API_KEY",
        },
      ];
    if (method === "providers.catalog")
      return ["one", "two", "three", "one"].map((id) => ({ id, contextWindow: 10_000_000 }));
    throw new Error(method);
  });
});

it("sends API configuration through the backend and clears the key after saving", async () => {
  render(<MinervaSettings />);
  expect(screen.getByRole("region", { name: "Minerva" })).toBeInTheDocument();

  await waitFor(() => expect(screen.getByRole("button", { name: "Sign in with ChatGPT" })).toBeEnabled());
  await waitFor(() => expect(screen.getByRole("button", { name: "Add model provider…" })).toBeEnabled());
  expect(rpc.mock.calls.filter(([method]) => method === "providers.list")).toHaveLength(1);
  fireEvent.click(screen.getByRole("button", { name: "Add model provider…" }));
  await screen.findByLabelText("Provider ID");
  fireEvent.change(screen.getByLabelText("Provider ID"), { target: { value: "local" } });
  fireEvent.change(screen.getByLabelText("Provider name"), { target: { value: "Local" } });
  fireEvent.change(screen.getByLabelText("API base URL"), { target: { value: "https://example.test/v1" } });
  fireEvent.click(
    within(screen.getByRole("dialog", { name: "Add model provider…" })).getByRole("button", {
      name: "Fetch model list",
    }),
  );
  await screen.findByText("three");
  expect(screen.getByLabelText("Context window · two")).toHaveAttribute("placeholder", "10000000");
  fireEvent.click(screen.getAllByRole("button", { name: "Move model up" })[1]!);
  fireEvent.click(screen.getAllByRole("button", { name: "Remove model" })[2]!);
  fireEvent.change(screen.getByLabelText("Context window · two"), { target: { value: "98304" } });
  fireEvent.click(screen.getByRole("checkbox", { name: "Read USD balance via the credit grants API" }));
  fireEvent.change(screen.getByLabelText("API key"), { target: { value: "fixture-key" } });
  fireEvent.click(
    within(screen.getByRole("dialog", { name: "Add model provider…" })).getByRole("button", { name: "Save" }),
  );
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("providers.save", {
      id: "local",
      name: "Local",
      baseUrl: "https://example.test/v1",
      models: ["two", "one"],
      modelWindows: { one: { discovered: 10_000_000 }, two: { discovered: 10_000_000, limit: 98304 } },
      apiKey: "fixture-key",
      creditGrants: true,
      protocol: "openai-chat",
      isNew: true,
    }),
  );
  await screen.findByRole("button", { name: "Add model provider…" });
  expect(screen.queryByLabelText("API key")).not.toBeInTheDocument();
});

it("fills the endpoint from a known service so only the key is typed", async () => {
  render(<MinervaSettings />);
  await waitFor(() => expect(screen.getByRole("button", { name: "Add model provider…" })).toBeEnabled());
  fireEvent.click(screen.getByRole("button", { name: "Add model provider…" }));
  await screen.findByLabelText("Provider ID");
  fireEvent.click(screen.getByLabelText("Known service"));
  const options = await screen.findAllByText("DeepSeek");
  fireEvent.click(options[options.length - 1]!);
  await waitFor(() => expect(screen.getByLabelText("API base URL")).toHaveValue("https://api.deepseek.com"));
  expect(screen.getByLabelText("Provider ID")).toHaveValue("deepseek");
  expect(screen.getByText("deepseek-chat")).toBeInTheDocument();
});

it("lists all saved providers and opens only the selected provider", async () => {
  const provider = { baseUrl: "https://example.test/v1", protocol: "openai-chat", hasKey: true };
  const fallback = rpc.getMockImplementation()!;
  rpc.mockImplementation(async (method: string) =>
    method === "providers.list"
      ? [
          { ...provider, id: "first", name: "First provider", models: ["first-model"] },
          { ...provider, id: "second", name: "Second provider", models: ["second-model"] },
        ]
      : fallback(method),
  );
  render(<MinervaSettings />);
  expect(await screen.findByText(/First provider/)).toBeInTheDocument();
  expect(screen.getByText(/Second provider/)).toBeInTheDocument();
  expect(screen.queryByLabelText("Provider ID")).not.toBeInTheDocument();
  await waitFor(() => expect(screen.getByRole("button", { name: "Add model provider…" })).toBeEnabled());
  fireEvent.mouseDown(screen.getByText("Second provider"));
  await screen.findByLabelText("Provider ID");
  expect(screen.getByLabelText("Provider ID")).toHaveValue("second");
  expect(screen.getByText("second-model")).toBeInTheDocument();
  expect(screen.getByText(/First provider/)).toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByText(/First provider/)).toBeInTheDocument();
  expect(screen.getAllByText(/Second provider/)).toHaveLength(2);
});

it("loads the default run limit and saves an explicit limit or zero", async () => {
  const fallback = rpc.getMockImplementation()!;
  rpc.mockImplementation((method, params) =>
    method === "settings.setStepLimit" ? Promise.resolve(params.limit) : fallback(method, params),
  );
  render(<MinervaSettings />);
  const field = screen.getByRole("spinbutton", { name: "Minerva steps per run" });
  await waitFor(() => expect(field).toHaveValue(0));
  const save = screen.getByRole("button", { name: "Save step limit" });
  expect(save).toBeDisabled();
  fireEvent.change(field, { target: { value: "12" } });
  fireEvent.click(save);
  await waitFor(() => expect(save).toBeDisabled());
  expect(rpc).toHaveBeenCalledWith("settings.setStepLimit", { limit: 12 });
  fireEvent.change(field, { target: { value: "0" } });
  fireEvent.click(save);
  await waitFor(() => expect(save).toBeDisabled());
  expect(rpc).toHaveBeenCalledWith("settings.setStepLimit", { limit: 0 });
});
