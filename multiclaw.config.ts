import { defineConfig, agents } from "multiclaw"

export default defineConfig({
  name: "metabook",
  workDir: ".",
  leader: agents.leader({ provider: "codex", model: "gpt-6.1-sol" }),
  context: {
    projectName: "metabook",
  },
  defaults: {
    provider: "codex",
    model: "gpt-6.1-sol",
  },
  agents: [
    agents.productManager({ provider: "codex", model: "gpt-6.1-sol" }),
    agents.architect({ provider: "codex", model: "gpt-6.1-sol", dependsOn: ["product-manager"] }),
    agents.archDesignReviewer({ provider: "codex", model: "gpt-6.1-sol", dependsOn: ["architect"] }),
    agents.backendDeveloper({ provider: "codex", model: "gpt-6.1-sol", dependsOn: ["arch-design-reviewer"] }),
    agents.uiDesigner({ provider: "codex", model: "gpt-6.1-sol", dependsOn: ["arch-design-reviewer"] }),
    agents.uiDesignReviewer({ provider: "codex", model: "gpt-6.1-sol", dependsOn: ["ui-designer"] }),
    agents.frontendDeveloper({
      provider: "codex",
      model: "gpt-6.1-sol",
      dependsOn: ["backend-developer", "ui-design-reviewer"],
    }),
    agents.tester({ provider: "codex", model: "gpt-6.1-sol", dependsOn: ["frontend-developer"] }),
    agents.codeReviewer({ provider: "codex", model: "gpt-6.1-sol", dependsOn: ["tester"] }),
    agents.devops({ provider: "codex", model: "gpt-6.1-sol", dependsOn: ["tester"] }),
  ],
})
