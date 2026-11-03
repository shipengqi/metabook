import { defineConfig, agents } from "multiclaw"

export default defineConfig({
  name: "metabook",
  workDir: ".",
  leader: agents.leader(),
  context: {
    projectName: "metabook",
  },
  defaults: {
    provider: "claude",
  },
  agents: [
    agents.productManager(),
    agents.architect({ dependsOn: ["product-manager"] }),
    agents.archDesignReviewer({ dependsOn: ["architect"] }),
    agents.backendDeveloper({ dependsOn: ["arch-design-reviewer"] }),
    agents.uiDesigner({ dependsOn: ["arch-design-reviewer"] }),
    agents.uiDesignReviewer({ dependsOn: ["ui-designer"] }),
    agents.frontendDeveloper({ dependsOn: ["backend-developer", "ui-design-reviewer"] }),
    agents.tester({ dependsOn: ["frontend-developer"] }),
    agents.codeReviewer({ dependsOn: ["tester"] }),
    agents.devops({ dependsOn: ["tester"] }),
  ],
})
