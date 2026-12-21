---
name: cantus
description: Cantus engineering workflow skill: live contracts (`cantus.toml` + `docs/`), cross-language static gates (`cantus check --strict`), one-click verification (`cantus verify`), bounded pre-edit context (`cantus context`), and taste rules (`cantus taste add`).
---

# Cantus · 极简工程真值与门禁工作流

人定边界与结果，多 Agent 自主收敛，只在越界或需要拍板时打扰人。

## 核心步骤

1. **新项目起步 / 读现有真值**
   - 新仓库先跑 `cantus init`；已有仓库先看 `cantus map` 掌握契约树、模块拓扑与偏好规则。
   - 涉及陌生领域或性能假设时，先做 15 分钟可运行 Spike，写入 `docs/research/spike-<slug>.md` 并给出明确 `Decision: GO` 或 `Decision: NO-GO`（`cantus check` 自动校验）。
2. **编辑前加载精简约束**
   - 已安装 Hook（`cantus hook install --host claude|cursor`）会自动注入；未安装 Hook 时，改受控文件前先执行：
     ```bash
     cantus context --for-path <path> --format hook
     ```
   - 如输出被预算截断，按提示执行 `cantus show <CONTRACT_ID>` 按需深读。
3. **严守边界，不靠口头自律**
   - 契约文档只写读代码推不出的内容（不变量、边界、非显然取舍、验收判据）；
   - 高频人工纠偏优先升级为 `cantus.toml` 中的 `[[pattern_rule]]` / `[[import_rule]]` 硬门禁，或用一句话沉淀为偏好：
     ```bash
     cantus taste add --category "<类别>" --statement "<一句话规则>" [--global]
     ```
4. **交付前必过自动化门禁**
   - 运行 `cantus verify`（执行全部 `[[verifier]]` 与 `cantus check --strict`）；
   - 若 `cantus check` 提示 `contract_drift`（改了契约绑定代码却未动对应 `docs/*.md`），核对不变量是否变化并按需同步文档；
   - 全部绿灯后简短汇报变更与实测结果，不发无异常流水账。
