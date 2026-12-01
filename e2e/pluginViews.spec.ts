import { expect, test } from "./fixtures";
import type { ViewEvent } from "../src/bindings";

test("OE environments title menu switches to windowless clients and back", async ({ page }, testInfo) => {
  await page.goto("/");
  await expect(page.locator("#splash")).toHaveCount(0, { timeout: 45_000 });
  await page.getByRole("button", { name: "Workspace mode" }).click();
  await page.getByRole("option", { name: "Development", exact: true }).click();
  await page.evaluate(async () => {
    const backendModule = "/src/features/plugins/backend.ts";
    const storeModule = "/src/features/plugins/store.ts";
    const { createMemoryPluginsBackend, setPluginsBackend } = await import(/* @vite-ignore */ backendModule);
    const { usePlugins } = await import(/* @vite-ignore */ storeModule);
    const base = createMemoryPluginsBackend();
    const pluginId = "minerva.east-express";
    setPluginsBackend({
      ...base,
      viewEvent: async (_pluginId: string, id: string, event: ViewEvent) => {
        if (event.kind === "button" && event.id === "refresh") {
          document.documentElement.dataset.refreshedPluginView = id;
        }
      },
      renderView: async (_pluginId: string, id: string) => ({
        toolbar: [{ id: "refresh", label: "Обновить список", icon: "refresh", enabled: true }],
        body:
          id === "running-clients"
            ? {
                kind: "list",
                value: [
                  { key: "42", label: "FME.exe", detail: "PID\u00a023764 · без\u00a0окна" },
                  { key: "81", label: "OEService.exe", detail: "PID\u00a027768 · без\u00a0окна" },
                ],
              }
            : { kind: "message", value: "Окружений пока нет" },
        status: id === "running-clients" ? "Процессов: 2" : null,
      }),
    });
    usePlugins.setState({
      plugins: [{ ...(await base.list()).plugins[0], id: pluginId, status: "inactive" }],
      ui: [
        ["environments", "Окружения"],
        ["running-clients", "Запущенные"],
      ].map(([id, title]) => ({
        pluginId,
        point: "views",
        key: id,
        decl: { id, title, location: "left", group: "environments", icon: "database" },
      })),
    });
  });
  await page.locator('[data-stripe-button="plugin.minerva.east-express.group:environments"]').click();
  const pane = page.locator('[data-toolwindow="plugin.minerva.east-express.group:environments"]');
  await pane.getByRole("button", { name: "Окружения", exact: true }).click();
  await expect(page.getByRole("menuitemcheckbox", { name: "Окружения" })).toHaveAttribute("aria-checked", "true");
  await testInfo.attach("OE view switcher", {
    body: await page.screenshot({ animations: "disabled" }),
    contentType: "image/png",
  });
  await page.getByRole("menuitemcheckbox", { name: "Запущенные" }).click();
  await expect(pane.getByRole("button", { name: "Запущенные", exact: true })).toBeVisible();
  await expect(pane.getByRole("tablist")).toHaveCount(0);
  const refresh = pane.locator("header").getByRole("button", { name: "Обновить список" });
  await expect(refresh).toBeVisible();
  await expect(pane.getByRole("toolbar")).toHaveCount(0);
  await refresh.click();
  await expect(page.locator("html")).toHaveAttribute("data-refreshed-plugin-view", "running-clients");
  await expect(pane.getByRole("option", { name: /FME\.exe\s+PID\s+23764.*без\s+окна/ })).toBeVisible();
  await expect(pane.getByRole("option", { name: /OEService\.exe\s+PID\s+27768.*без\s+окна/ })).toBeVisible();
  await testInfo.attach("Running OE processes", {
    body: await pane.screenshot({ animations: "disabled" }),
    contentType: "image/png",
  });
  await pane.getByRole("button", { name: "Запущенные", exact: true }).click();
  await page.getByRole("menuitemcheckbox", { name: "Окружения" }).click();
  await expect(pane.getByText("Окружений пока нет")).toBeVisible();
  await expect(refresh).toHaveCount(1);
  await refresh.click();
  await expect(page.locator("html")).toHaveAttribute("data-refreshed-plugin-view", "environments");
});

test("plugin view groups keep their own title menus and disappear when no view applies", async ({
  workbench: page,
}) => {
  await page.evaluate(async () => {
    const backendModule = "/src/features/plugins/backend.ts";
    const storeModule = "/src/features/plugins/store.ts";
    const { createMemoryPluginsBackend, setPluginsBackend } = await import(/* @vite-ignore */ backendModule);
    const { usePlugins } = await import(/* @vite-ignore */ storeModule);
    const base = createMemoryPluginsBackend();
    const template = (await base.list()).plugins[0];
    const plugins = ["test.views", "test.other"].map((id) => ({ ...template, id, status: "inactive" }));
    setPluginsBackend({
      ...base,
      renderView: async (_pluginId: string, id: string) => ({
        toolbar: [],
        body: { kind: "message", value: `${id} content` },
        status: null,
      }),
    });
    const view = (pluginId: string, id: string, title: string, when?: string, group?: string) => ({
      pluginId,
      point: "views",
      key: id,
      decl: { id, title, location: "right", when, group },
    });
    usePlugins.setState({
      plugins,
      ui: [
        view("test.views", "routes", "Framework", "plugin.test.views.ready", "framework"),
        view("test.views", "beans", "Beans", "plugin.test.views.beans", "framework"),
        view("test.views", "legacy", "Legacy"),
        view("test.other", "routes", "Other framework", undefined, "framework"),
      ],
    });
  });
  const group = page.locator('[data-stripe-button="plugin.test.views.group:framework"]');
  const other = page.locator('[data-stripe-button="plugin.test.other.group:framework"]');
  await expect(group).toHaveCount(0);
  await expect(other).toBeVisible();
  await expect(page.locator('[data-stripe-button="plugin.test.views.legacy"]')).toBeVisible();
  const context = async (ready: boolean, beans: boolean) =>
    page.evaluate(
      async ({ ready, beans }) => {
        const module = "/src/platform/context.ts";
        const { setContext } = await import(/* @vite-ignore */ module);
        setContext("plugin.test.views.ready", ready);
        setContext("plugin.test.views.beans", beans);
      },
      { ready, beans },
    );
  await context(true, true);
  await expect(group).toBeVisible();
  await group.click();
  const pane = page.locator('[data-toolwindow="plugin.test.views.group:framework"]');
  await expect(pane.getByText("routes content")).toBeVisible();
  await pane.getByRole("button", { name: "Framework", exact: true }).click();
  await expect(page.getByRole("menuitemcheckbox")).toHaveText(["Framework", "Beans"]);
  await page.getByRole("menuitemcheckbox", { name: "Beans", exact: true }).click();
  await expect(pane.getByText("beans content")).toBeVisible();
  await context(true, false);
  await expect(pane.getByRole("button", { name: "Beans", exact: true })).toHaveCount(0);
  await expect(pane.getByText("routes content")).toBeVisible();
  await context(false, false);
  await expect(group).toHaveCount(0);
  await expect(pane).toHaveCount(0);
  await expect(other).toBeVisible();
});
