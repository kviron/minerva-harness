import { readFileSync } from "node:fs";
import { expect, test } from "./fixtures";
import type { SettingSchema } from "../src/features/plugins/settings";

type SchemaField = Omit<SettingSchema, "key" | "title" | "default" | "items" | "properties"> & {
  title?: string;
  default?: unknown;
  enum?: string[];
  items?: SchemaField;
  properties?: Record<string, SchemaField>;
};

const fixture = "crates/ide-plugin/tests/fixtures/settings-pages/";
const fields = (name: string) =>
  Object.entries(
    (JSON.parse(readFileSync(`${fixture}${name}.json`, "utf8")) as { properties: Record<string, SchemaField> })
      .properties,
  ).map(([key, value]) => {
    const convert = (key: string, value: SchemaField): SettingSchema => ({
      ...value,
      key,
      options: value.enum,
      title: value.title ?? key,
      default:
        value.default ??
        (value.type === "array"
          ? []
          : value.type === "object"
            ? Object.fromEntries(Object.entries(value.properties ?? {}).map(([k, v]) => [k, convert(k, v).default]))
            : value.type === "boolean"
              ? false
              : value.type === "string"
                ? ""
                : 0),
      items: value.items ? convert("item", value.items) : undefined,
      properties: value.properties ? Object.entries(value.properties ?? {}).map(([k, v]) => convert(k, v)) : undefined,
    });
    return convert(key, value);
  });

test("root plugin settings appear alongside built-in sections", async ({ workbench: page }, testInfo) => {
  await page.evaluate(async () => {
    const module = "/src/features/plugins/projection.ts";
    const { uiPoint } = await import(/* @vite-ignore */ module);
    uiPoint("settings").project(
      {
        pluginId: "minerva.east-express",
        point: "settings",
        key: "settings",
        decl: {
          title: "Восточный экспресс",
          root: true,
          properties: [],
          pages: [
            {
              id: "about",
              title: "О плагине",
              properties: [],
              actions: [{ title: "Показать версию", command: "about" }],
            },
          ],
        },
      },
      {},
    );
  });
  await page.keyboard.press("Meta+,");
  const dialog = page.getByRole("dialog", { name: "Settings", exact: true });
  const root = dialog.getByRole("treeitem", { name: "Восточный экспресс", exact: true });
  await expect(root).toHaveAttribute("aria-level", "1");
  await expect(dialog.getByRole("treeitem", { name: "Plugins", exact: true })).toHaveAttribute("aria-level", "1");
  await root.click();
  await page.keyboard.press("ArrowRight");
  const about = dialog.getByRole("treeitem", { name: "О плагине", exact: true });
  await expect(about).toHaveAttribute("aria-level", "2");
  await about.click();
  await expect(dialog.getByRole("button", { name: "Показать версию", exact: true })).toBeVisible();
  await testInfo.attach("root settings", {
    body: await dialog.screenshot({ animations: "disabled" }),
    contentType: "image/png",
  });
});

test("OE user credentials show a global login and a masked secret", async ({ page }, testInfo) => {
  const schema = JSON.parse(readFileSync("plugins/east-express/schemas/settings/user.json", "utf8")) as {
    properties: Record<string, SchemaField>;
  };
  const properties = Object.entries(schema.properties).map(([key, value]) => ({ key, ...value }));
  const tasksSchema = JSON.parse(readFileSync("plugins/east-express/schemas/settings/tasks.json", "utf8")) as {
    properties: Record<string, SchemaField>;
  };
  const tasksProperties = Object.entries(tasksSchema.properties).map(([key, value]) => ({ key, ...value }));
  await page.goto("/");
  await expect(page.locator("#splash")).toHaveCount(0, { timeout: 45_000 });
  await page.evaluate(
    async ({ properties, tasksProperties }) => {
      const projectionModule = "/src/features/plugins/projection.ts";
      const storeModule = "/src/features/plugins/store.ts";
      const backendModule = "/src/features/plugins/backend.ts";
      const { uiPoint } = await import(/* @vite-ignore */ projectionModule);
      const { usePlugins } = await import(/* @vite-ignore */ storeModule);
      const { pluginsBackend } = await import(/* @vite-ignore */ backendModule);
      pluginsBackend().runCommand = async (_plugin: string, command: string) =>
        command === "check-tasks-mcp" ? "Соединение установлено." : null;
      const pluginId = "minerva.east-express";
      usePlugins.setState({
        plugins: [{ id: pluginId, name: "Восточный экспресс" }],
        ui: [
          {
            pluginId,
            point: "secrets",
            key: "oe-user-password",
            decl: { name: "oe-user-password", label: "Пароль пользователя OE" },
          },
          {
            pluginId,
            point: "secrets",
            key: "tasks-mcp-token",
            decl: { name: "tasks-mcp-token", label: "Токен MCP" },
          },
        ],
      });
      uiPoint("settings").project(
        {
          pluginId,
          point: "settings",
          key: "settings",
          decl: {
            title: "Восточный экспресс",
            root: true,
            properties: [],
            pages: [
              {
                id: "user",
                title: "Пользователь",
                global: true,
                secretNames: ["oe-user-password"],
                properties,
              },
              {
                id: "tasks",
                title: "Задачи",
                global: true,
                secretNames: ["tasks-mcp-token"],
                properties: tasksProperties,
                actions: [{ title: "Проверить соединение", command: "check-tasks-mcp" }],
              },
            ],
          },
        },
        {},
      );
    },
    { properties, tasksProperties },
  );
  await page.keyboard.press("Meta+,");
  const dialog = page.getByRole("dialog", { name: "Settings", exact: true });
  await dialog.getByRole("textbox", { name: "Search settings" }).fill("Пользователь");
  await dialog.getByRole("treeitem", { name: "Пользователь", exact: true }).click();
  await dialog.getByRole("textbox", { name: "Search settings" }).clear();
  await expect(dialog.getByRole("textbox", { name: "Логин пользователя OE" })).toBeVisible();
  await expect(dialog.getByRole("textbox", { name: "Логин OEDN" })).toBeVisible();
  await expect(dialog.locator('input[type="password"]')).toHaveCount(1);
  await expect(dialog.getByLabel("Value of Пароль пользователя OE")).toHaveAttribute("type", "password");
  await expect(dialog.getByText("This project", { exact: true })).toHaveCount(0);
  await testInfo.attach("OE user settings", {
    body: await dialog.screenshot({ animations: "disabled" }),
    contentType: "image/png",
  });
  const password = dialog.getByLabel("Value of Пароль пользователя OE");
  await password.fill("synthetic-test-password");
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await expect(dialog.getByText("Stored", { exact: true })).toBeVisible();
  await expect(password).toHaveValue("");
  await dialog.getByRole("textbox", { name: "Search settings" }).fill("Задачи");
  await dialog.getByRole("treeitem", { name: "Задачи", exact: true }).click();
  await dialog.getByRole("textbox", { name: "Search settings" }).clear();
  await expect(dialog.getByRole("textbox", { name: "Эндпоинт MCP задач" })).toHaveValue("https://mcp.oe-it.ru/proxy/");
  await expect(dialog.getByLabel("Value of Токен MCP")).toHaveAttribute("type", "password");
  await expect(dialog.getByLabel("Value of Пароль пользователя OE")).toHaveCount(0);
  await expect(dialog.getByRole("button", { name: "Проверить соединение" })).toBeVisible();
  await expect(dialog.getByText("This project", { exact: true })).toHaveCount(0);
  await testInfo.attach("Tasks MCP settings", {
    body: await dialog.screenshot({ animations: "disabled" }),
    contentType: "image/png",
  });
  const token = dialog.getByLabel("Value of Токен MCP");
  await token.fill("synthetic-tasks-token");
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await expect(dialog.getByText("Stored", { exact: true })).toBeVisible();
  await expect(token).toHaveValue("");
  await dialog.getByRole("button", { name: "Проверить соединение" }).click();
  await expect(dialog.getByText("Соединение установлено.", { exact: true })).toBeVisible();
  await testInfo.attach("Tasks MCP connection success", {
    body: await dialog.screenshot({ animations: "disabled" }),
    contentType: "image/png",
  });
});

test("plugin settings pages stage edits, apply before actions and discard on Cancel", async ({ workbench: page }) => {
  const templates = fields("templates");
  const llm = fields("llm");
  await page.evaluate(
    async ({ templates, llm }) => {
      const module = "/src/features/plugins/projection.ts";
      const { uiPoint } = await import(/* @vite-ignore */ module);
      const decl = {
        title: "Model Profiles",
        properties: [...templates, ...llm],
        pages: [
          { id: "templates", title: "Commit Template", properties: templates },
          { id: "llm", title: "LLM Settings", properties: llm, actions: [{ title: "Test", command: "test" }] },
        ],
      };
      uiPoint("settings").project({ pluginId: "settings-pages", point: "settings", key: "settings", decl }, {});
      {
        const backendModule = "/src/features/plugins/backend.ts";
        const { pluginsBackend } = await import(/* @vite-ignore */ backendModule);
        pluginsBackend().runCommand = async () => {
          throw new Error("Example provider unavailable");
        };
      }
    },
    { templates, llm },
  );
  await page.keyboard.press("Meta+,");
  const dialog = page.getByRole("dialog", { name: "Settings", exact: true });
  const search = dialog.getByRole("textbox", { name: "Search settings" });
  await search.fill("LLM Settings");
  await dialog.getByRole("treeitem", { name: "LLM Settings", exact: true }).click();
  await search.clear();
  await dialog.getByRole("treeitem", { name: "Plugins", exact: true }).click();
  await page.keyboard.press("ArrowRight");
  await dialog.getByRole("treeitem", { name: "Model Profiles", exact: true }).click();
  await page.keyboard.press("ArrowRight");
  await dialog.getByRole("treeitem", { name: "LLM Settings", exact: true }).click();
  await dialog.getByRole("button", { name: "Add", exact: true }).click();
  const name = dialog.getByRole("textbox", { name: "Model profiles: Name 1", exact: true });
  await name.fill("Cloud");
  if (process.env.SETTINGS_EVIDENCE)
    await page.screenshot({ path: `${process.env.SETTINGS_EVIDENCE}/after-1.png`, animations: "disabled" });
  await dialog.getByRole("button", { name: "Test", exact: true }).click();
  await expect(dialog.getByRole("alert")).toHaveText("Example provider unavailable");
  await expect(dialog.getByRole("button", { name: "Apply", exact: true })).toBeDisabled();
  if (process.env.SETTINGS_EVIDENCE)
    await page.screenshot({ path: `${process.env.SETTINGS_EVIDENCE}/after-2.png`, animations: "disabled" });
  await name.fill("Discard me");
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  await page.keyboard.press("Meta+,");
  await expect(name).toHaveValue("Cloud");
  await search.fill("Commit Template");
  await dialog.getByRole("treeitem", { name: "Commit Template", exact: true }).click();
  await search.clear();
  await expect(dialog.getByRole("table", { name: "Allowed commit types" })).toBeVisible();
  if (process.env.SETTINGS_EVIDENCE)
    await page.screenshot({ path: `${process.env.SETTINGS_EVIDENCE}/after-3.png`, animations: "disabled" });
  const types = dialog.getByRole("table", { name: "Allowed commit types" }).getByRole("textbox");
  await types.first().fill("docs");
  await search.fill("LLM Settings");
  await dialog.getByRole("treeitem", { name: "LLM Settings", exact: true }).click();
  await search.clear();
  await name.fill("Reset only this page");
  await dialog.getByRole("button", { name: "Reset", exact: true }).click();
  await expect(name).toHaveValue("Cloud");
  await search.fill("Commit Template");
  await dialog.getByRole("treeitem", { name: "Commit Template", exact: true }).click();
  await search.clear();
  await expect(types.first()).toHaveValue("docs");
  await dialog.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(dialog.getByRole("button", { name: "Apply", exact: true })).toBeDisabled();
});
