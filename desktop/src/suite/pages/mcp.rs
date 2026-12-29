//! The MCP servers of the project and the skills that are installed.
use super::prelude::*;
use huddlemux_core::mcp_manage::Inventory;
use iced::widget::column;

/// So many skills are listed.
const SKILLS: usize = 60;

impl App {
    pub(in crate::suite) fn mcp_page(&self, c: Ink) -> Page<'_> {
        let suite = &self.extra.suite;
        let key = self.panel_key(&suite.mcp_request).unwrap_or_default();
        let page = |body| Page::new(body).refresh(Act::McpRefresh, suite.mcp_busy);
        if key == 0 || suite.mcp_busy && suite.mcp.servers.is_empty() {
            return page(column![waits("Sunucular ve beceriler okunuyor…", c)]);
        }
        let ready = !suite.mcp_name.trim().is_empty() && !suite.mcp_target.trim().is_empty();
        let add = ready.then(|| Act::McpAdd(key).into());
        page(column![
            servers(&suite.mcp, key, c),
            self.mcp_new(key, c),
            skills(&suite.mcp, key, c),
            hint(
                "Sunucular yalnızca Claude Code için ve yalnızca bu bilgisayarda kapanır. Açık sohbetlerde asistan yeniden başlayınca geçerli olur.",
                c
            )
        ])
        .action(press("Sunucuyu ekle", Look::Primary, add))
    }
    fn mcp_new(&self, key: u64, c: Ink) -> El<'_> {
        let suite = &self.extra.suite;
        let name = field("Örnek: belgeler", &suite.mcp_name).on_input(|s| Act::McpName(s).into());
        let target = field("Komut veya https:// adresi", &suite.mcp_target)
            .on_input(|s| Act::McpTarget(s).into())
            .on_submit(Act::McpAdd(key).into());
        let fields = vec![
            labelled("Yeni sunucunun adı", name, None, c),
            labelled("Komutu veya adresi", target, None, c),
        ];
        form([Some(beside(self.tool_room(), fields))], c)
    }
}
fn servers<'a>(all: &Inventory, key: u64, c: Ink) -> El<'a> {
    if all.servers.is_empty() {
        let words = "Bu projede MCP sunucusu yok. Aşağıdan ekleyebilirsin.";
        return nothing("server", words, None, c);
    }
    let rows = all.servers.iter().map(|server| {
        let turn = Act::McpToggleServer(key, server.name.clone(), !server.enabled);
        Item::own(server.name.clone())
            .own_note(server.target.clone(), c)
            .act(switch(server.enabled, turn.into(), c))
            .view(c)
    });
    let count = Some(count(all.servers.len(), c));
    part("MCP sunucuları", count, rows, c)
}
fn skills<'a>(all: &Inventory, key: u64, c: Ink) -> El<'a> {
    if all.skills.is_empty() {
        return hint("Kurulu beceri bulunamadı.", c);
    }
    let rows = all.skills.iter().take(SKILLS).map(|skill| {
        // Keep the protocol key for toggles, including on older SSH hosts.
        let owner = match skill.owner.as_str() {
            "Ortak" => crate::lang::say("Paylaşılan"),
            other => other.into(),
        };
        let turn =
            Act::McpToggleSkill(key, skill.owner.clone(), skill.name.clone(), !skill.enabled);
        Item::own(skill.name.clone())
            .own_note(owner, c)
            .act(switch(skill.enabled, turn.into(), c))
            .view(c)
    });
    part("Beceriler", Some(count(all.skills.len(), c)), rows, c)
}
