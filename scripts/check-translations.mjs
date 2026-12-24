// Falha se algum texto passado a t() não tiver inglês e espanhol, ou se as
// lacunas {assim} de uma tradução não forem as mesmas do português.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const src = fileURLToPath(new URL("../src", import.meta.url));
const texts = join(src, "lib/locales/texts.ts");
const parse = (file) => ts.createSourceFile(file, readFileSync(file, "utf8"), ts.ScriptTarget.Latest, true);

const tables = ts.transpileModule(readFileSync(texts, "utf8"), {
  compilerOptions: { module: ts.ModuleKind.ESNext },
}).outputText;
const { TEXTS, ENGINE } = await import(`data:text/javascript,${encodeURIComponent(tables)}`);

const translated = new Set(TEXTS.map((row) => row[0]));
const holes = (text) => (text.match(/\{\w+\}/g) ?? []).sort().join();
const problems = [...TEXTS, ...ENGINE]
  .filter((row) => row.length !== 3 || row.some((text) => holes(text) !== holes(row[0])))
  .map((row) => `lacunas diferentes: ${row[0]}`);

for (const name of readdirSync(src, { recursive: true })) {
  if (!/\.tsx?$/.test(name)) continue;
  const file = parse(join(src, name));
  (function walk(node) {
    if (ts.isCallExpression(node) && node.expression.getText(file) === "t") {
      const [key] = node.arguments;
      if (!ts.isStringLiteralLike(key)) problems.push(`${name}: t() precisa de um texto fixo`);
      else if (!translated.has(key.text)) problems.push(`${name}: sem tradução: ${key.text}`);
    }
    ts.forEachChild(node, walk);
  })(file);
}

if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
