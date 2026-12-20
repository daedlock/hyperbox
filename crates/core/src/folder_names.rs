//! Folder roles from folder names, for a server that marks no folder with a role (IMAP
//! SPECIAL-USE, RFC 6154; a JMAP mailbox role). The server's mark always wins: a name gives a
//! role only when no folder has that role. English names come first; a localized name (Yandex's
//! "Архив", GMX's "Gesendet") gives a role only when no folder has the role from the server or
//! from an English name, so a server with marks or English names sees no change. A localized
//! name counts only on a top-level folder: a person's own "Work/Archiv" stays their folder.

use unicode_normalization::UnicodeNormalization;

use crate::contract::model::FolderRole;
use crate::contract::source::RemoteFolder;

/// Gives roles by name to the folders that have none, in place: first the English names, then
/// the localized ones on the folders for which `top_level` is true. A role that a folder has
/// already is never given again, and the first folder in the list with a matching name gets it.
pub fn assign_roles(folders: &mut [RemoteFolder], top_level: impl Fn(&RemoteFolder) -> bool) {
    give_roles(folders, english_role, |_| true);
    give_roles(folders, localized_role, top_level);
}

/// One pass of [`assign_roles`]: the role `names` reads from each folder's name.
fn give_roles(
    folders: &mut [RemoteFolder],
    names: fn(&str) -> Option<FolderRole>,
    counts: impl Fn(&RemoteFolder) -> bool,
) {
    for i in 0..folders.len() {
        if folders[i].role.is_none()
            && counts(&folders[i])
            && let Some(role) = names(&folders[i].name)
            && !folders.iter().any(|f| f.role == Some(role))
        {
            folders[i].role = Some(role);
        }
    }
}

/// The role of a name that common servers and clients use in English (Dovecot, Courier,
/// Exchange, Thunderbird).
fn english_role(name: &str) -> Option<FolderRole> {
    Some(match normalize(name).as_str() {
        "sent" | "sent items" | "sent messages" | "sent mail" => FolderRole::Sent,
        "drafts" | "draft" => FolderRole::Drafts,
        "trash" | "deleted items" | "deleted messages" | "bin" => FolderRole::Trash,
        "junk" | "spam" | "junk e-mail" | "junk email" | "bulk mail" => FolderRole::Spam,
        "archive" | "archives" => FolderRole::Archive,
        "all mail" => FolderRole::All,
        "starred" | "flagged" => FolderRole::Starred,
        _ => return None,
    })
}

/// The role of a localized name from [`LOCALIZED`].
fn localized_role(name: &str) -> Option<FolderRole> {
    let name = normalize(name);
    LOCALIZED
        .iter()
        .find(|(_, _, names)| names.iter().any(|n| normalize(n) == name))
        .map(|(_, role, _)| *role)
}

/// The form names compare in: NFKC (full-width letters, composed accents), lowercase, without
/// direction marks (Hebrew and Arabic names), the spaces at the ends removed and the ones inside
/// made one.
fn normalize(name: &str) -> String {
    let folded: String = name
        .nfkc()
        .filter(|c| !matches!(c, '\u{200E}' | '\u{200F}'))
        .collect::<String>()
        .to_lowercase();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The names that mail servers and clients give the special folders in other languages, by
/// language, as they write them. Each one is in the default folder names or the name-to-role
/// table of a mail server or client: Yandex's folder list, Roundcube's default folders per
/// language, Gmail's localized system labels (the `[Gmail]/` folders), and the fallback tables
/// of imapflow, imapsync, Mailspring and FairEmail. Most Archive names are in imapflow's table
/// only: few servers name an archive folder by default. Left out: names that mean another
/// folder ("Исходящие" and "Postausgang" are the Outbox, "Wszystkie" is Gmail's All Mail) and
/// words that people use for folders of their own ("Lixo", "Szemét").
const LOCALIZED: &[(&str, FolderRole, &[&str])] = &[
    ("ru", FolderRole::Archive, &["Архив"]),
    ("ru", FolderRole::Sent, &["Отправленные"]),
    ("ru", FolderRole::Drafts, &["Черновики"]),
    (
        "ru",
        FolderRole::Trash,
        &["Удаленные", "Удалённые", "Корзина"],
    ),
    ("ru", FolderRole::Spam, &["Спам"]),
    ("uk", FolderRole::Archive, &["Архів", "Архіви"]),
    ("uk", FolderRole::Sent, &["Надіслані"]),
    ("uk", FolderRole::Drafts, &["Чернетки"]),
    ("uk", FolderRole::Trash, &["Кошик", "Видалені", "Смітник"]),
    ("uk", FolderRole::Spam, &["Спам", "Небажана пошта"]),
    ("de", FolderRole::Archive, &["Archiv"]),
    (
        "de",
        FolderRole::Sent,
        &["Gesendet", "Gesendete Elemente", "Gesendete Objekte"],
    ),
    ("de", FolderRole::Drafts, &["Entwürfe"]),
    (
        "de",
        FolderRole::Trash,
        &[
            "Papierkorb",
            "Gelöscht",
            "Gelöschte Elemente",
            "Gelöschte Objekte",
        ],
    ),
    ("de", FolderRole::Spam, &["Junk-E-Mail", "Spamverdacht"]),
    (
        "fr",
        FolderRole::Sent,
        &["Envoyés", "Éléments envoyés", "Messages envoyés"],
    ),
    ("fr", FolderRole::Drafts, &["Brouillons"]),
    (
        "fr",
        FolderRole::Trash,
        &["Corbeille", "Éléments supprimés"],
    ),
    (
        "fr",
        FolderRole::Spam,
        &["Courrier indésirable", "Pourriels", "Indésirables"],
    ),
    ("es", FolderRole::Archive, &["Archivo", "Archivados"]),
    (
        "es",
        FolderRole::Sent,
        &["Enviados", "Elementos enviados", "Enviadas"],
    ),
    ("es", FolderRole::Drafts, &["Borradores", "Borrador"]),
    (
        "es",
        FolderRole::Trash,
        &["Papelera", "Elementos eliminados", "Elementos borrados"],
    ),
    (
        "es",
        FolderRole::Spam,
        &["Correo no deseado", "Correo basura", "No deseado"],
    ),
    ("it", FolderRole::Archive, &["Archivio", "Archivi"]),
    (
        "it",
        FolderRole::Sent,
        &["Posta inviata", "Inviati", "Inviata"],
    ),
    ("it", FolderRole::Drafts, &["Bozze"]),
    ("it", FolderRole::Trash, &["Cestino", "Elementi eliminati"]),
    (
        "it",
        FolderRole::Spam,
        &["Posta indesiderata", "Indesiderata"],
    ),
    ("pt", FolderRole::Archive, &["Arquivo", "Arquivo morto"]),
    (
        "pt",
        FolderRole::Sent,
        &["Enviados", "E-mails enviados", "Correio enviado"],
    ),
    ("pt", FolderRole::Drafts, &["Rascunhos"]),
    (
        "pt",
        FolderRole::Trash,
        &[
            "Lixeira",
            "Itens excluídos",
            "Reciclagem",
            "Itens eliminados",
            "Itens apagados",
            "Caixote do lixo",
        ],
    ),
    (
        "pt",
        FolderRole::Spam,
        &["Lixo eletrônico", "Lixo eletrónico"],
    ),
    ("nl", FolderRole::Archive, &["Archief", "Archieven"]),
    (
        "nl",
        FolderRole::Sent,
        &["Verzonden", "Verzonden berichten"],
    ),
    ("nl", FolderRole::Drafts, &["Concepten"]),
    (
        "nl",
        FolderRole::Trash,
        &["Prullenbak", "Verwijderde items"],
    ),
    ("nl", FolderRole::Spam, &["Ongewenste e-mail", "Ongewenst"]),
    ("pl", FolderRole::Archive, &["Archiwum"]),
    ("pl", FolderRole::Sent, &["Wysłane", "Elementy wysłane"]),
    (
        "pl",
        FolderRole::Drafts,
        &["Kopie robocze", "Wersje robocze", "Szkice"],
    ),
    ("pl", FolderRole::Trash, &["Kosz", "Usunięte"]),
    ("pl", FolderRole::Spam, &["Wiadomości-śmieci", "Niechciane"]),
    ("cs", FolderRole::Archive, &["Archiv"]),
    ("cs", FolderRole::Sent, &["Odeslané", "Odeslaná pošta"]),
    ("cs", FolderRole::Drafts, &["Koncepty", "Rozepsané"]),
    (
        "cs",
        FolderRole::Trash,
        &["Koš", "Odstraněná pošta", "Odstraněné položky"],
    ),
    ("cs", FolderRole::Spam, &["Nevyžádaná pošta", "Nevyžádaná"]),
    ("tr", FolderRole::Archive, &["Arşiv", "Arşivler"]),
    (
        "tr",
        FolderRole::Sent,
        &["Gönderilmiş", "Gönderilmiş öğeler", "Gönderilmiş postalar"],
    ),
    ("tr", FolderRole::Drafts, &["Taslaklar", "Taslak"]),
    (
        "tr",
        FolderRole::Trash,
        &["Çöp", "Çöp Kutusu", "Silinmiş Öğeler"],
    ),
    (
        "tr",
        FolderRole::Spam,
        &["İstenmeyen", "Gereksiz", "Önemsiz"],
    ),
    ("sv", FolderRole::Archive, &["Arkiv"]),
    ("sv", FolderRole::Sent, &["Skickat"]),
    ("sv", FolderRole::Drafts, &["Utkast"]),
    (
        "sv",
        FolderRole::Trash,
        &["Papperskorg", "Papperskorgen", "Borttagna objekt"],
    ),
    ("sv", FolderRole::Spam, &["Skräp", "Skräppost"]),
    ("zh-CN", FolderRole::Archive, &["归档", "存档"]),
    (
        "zh-CN",
        FolderRole::Sent,
        &["已发送", "已发送邮件", "已发邮件", "已发送消息"],
    ),
    ("zh-CN", FolderRole::Drafts, &["草稿箱", "草稿"]),
    (
        "zh-CN",
        FolderRole::Trash,
        &["已删除邮件", "回收站", "废件箱"],
    ),
    ("zh-CN", FolderRole::Spam, &["垃圾邮件"]),
    ("zh-TW", FolderRole::Archive, &["封存", "存檔", "備存"]),
    ("zh-TW", FolderRole::Sent, &["寄件備份"]),
    ("zh-TW", FolderRole::Drafts, &["草稿匣", "草稿"]),
    ("zh-TW", FolderRole::Trash, &["垃圾桶", "已刪除項目"]),
    ("zh-TW", FolderRole::Spam, &["垃圾郵件", "垃圾信件"]),
    ("ja", FolderRole::Archive, &["アーカイブ"]),
    (
        "ja",
        FolderRole::Sent,
        &[
            "送信済み",
            "送信済みメール",
            "送信済みアイテム",
            "送信済みトレイ",
        ],
    ),
    ("ja", FolderRole::Drafts, &["下書き"]),
    (
        "ja",
        FolderRole::Trash,
        &["ごみ箱", "ゴミ箱", "削除済みアイテム"],
    ),
    ("ja", FolderRole::Spam, &["迷惑メール"]),
    (
        "ko",
        FolderRole::Archive,
        &["보관함", "보관 편지함", "저장 편지함"],
    ),
    ("ko", FolderRole::Sent, &["보낸 편지함", "보낸편지함"]),
    ("ko", FolderRole::Drafts, &["임시 보관함", "임시보관함"]),
    ("ko", FolderRole::Trash, &["휴지통", "지운 편지함"]),
    (
        "ko",
        FolderRole::Spam,
        &["스팸", "스팸 편지함", "스팸함", "정크 메일"],
    ),
    ("da", FolderRole::Archive, &["Arkiv"]),
    ("da", FolderRole::Sent, &["Sendt post", "Sendte mails"]),
    ("da", FolderRole::Drafts, &["Kladder"]),
    (
        "da",
        FolderRole::Trash,
        &["Papirkurv", "Slettede elementer"],
    ),
    ("da", FolderRole::Spam, &["Uønsket post", "Uønsket e-mail"]),
    ("nb", FolderRole::Archive, &["Arkiv"]),
    ("nb", FolderRole::Sent, &["Sendt", "Sendt e-post"]),
    ("nb", FolderRole::Drafts, &["Utkast", "Kladd"]),
    (
        "nb",
        FolderRole::Trash,
        &["Papirkurv", "Slettet", "Slettede elementer"],
    ),
    ("nb", FolderRole::Spam, &["Søppelpost", "Uønsket e-post"]),
    ("fi", FolderRole::Archive, &["Arkisto"]),
    ("fi", FolderRole::Sent, &["Lähetetyt", "Lähetetyt viestit"]),
    ("fi", FolderRole::Drafts, &["Luonnokset"]),
    ("fi", FolderRole::Trash, &["Roskakori", "Poistetut"]),
    ("fi", FolderRole::Spam, &["Roskaposti", "Roskapostit"]),
    ("hu", FolderRole::Archive, &["Archívum"]),
    (
        "hu",
        FolderRole::Sent,
        &["Elküldött elemek", "Elküldött", "Küldöttek"],
    ),
    ("hu", FolderRole::Drafts, &["Piszkozatok"]),
    ("hu", FolderRole::Trash, &["Kuka", "Törölt elemek"]),
    ("hu", FolderRole::Spam, &["Levélszemét", "Kéretlen"]),
    ("el", FolderRole::Archive, &["Αρχειοθήκη"]),
    ("el", FolderRole::Sent, &["Απεσταλμένα"]),
    ("el", FolderRole::Drafts, &["Πρόχειρα"]),
    (
        "el",
        FolderRole::Trash,
        &["Κάδος απορριμμάτων", "Διαγραμμένα"],
    ),
    ("el", FolderRole::Spam, &["Ανεπιθύμητα"]),
    ("ro", FolderRole::Archive, &["Arhivă", "Arhiva"]),
    ("ro", FolderRole::Sent, &["Trimise"]),
    ("ro", FolderRole::Drafts, &["Ciorne"]),
    (
        "ro",
        FolderRole::Trash,
        &["Gunoi", "Coș de gunoi", "Articole șterse"],
    ),
    ("ro", FolderRole::Spam, &["Mesaje nedorite"]),
    ("bg", FolderRole::Archive, &["Архив"]),
    ("bg", FolderRole::Sent, &["Изпратени"]),
    ("bg", FolderRole::Drafts, &["Чернови"]),
    ("bg", FolderRole::Trash, &["Кошче", "Изтрити"]),
    ("bg", FolderRole::Spam, &["Спам", "Нежелана поща"]),
    ("he", FolderRole::Archive, &["ארכיון"]),
    ("he", FolderRole::Sent, &["נשלח", "פריטים שנשלחו"]),
    ("he", FolderRole::Drafts, &["טיוטות"]),
    ("he", FolderRole::Trash, &["אשפה", "פריטים שנמחקו"]),
    ("he", FolderRole::Spam, &["דואר זבל", "זבל"]),
    ("ar", FolderRole::Archive, &["أرشيف", "الأرشيف"]),
    ("ar", FolderRole::Sent, &["البريد المرسل", "المرسلة"]),
    ("ar", FolderRole::Drafts, &["المسودات"]),
    ("ar", FolderRole::Trash, &["المهملات"]),
    (
        "ar",
        FolderRole::Spam,
        &["الرسائل غير المرغوب فيها", "الرسائل العشوائية"],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, role: Option<FolderRole>) -> RemoteFolder {
        RemoteFolder {
            remote_id: name.into(),
            name: name.into(),
            role,
        }
    }

    fn roles(folders: &[RemoteFolder]) -> Vec<(&str, Option<FolderRole>)> {
        folders.iter().map(|f| (f.name.as_str(), f.role)).collect()
    }

    /// Yandex marks Sent, Drafts, Trash and Spam, but not its archive: "Архив" becomes the
    /// Archive and the marks stay as they are.
    #[test]
    fn a_localized_name_fills_a_role_no_folder_has() {
        let mut folders = vec![
            folder("INBOX", Some(FolderRole::Inbox)),
            folder("Отправленные", Some(FolderRole::Sent)),
            folder("Черновики", Some(FolderRole::Drafts)),
            folder("Удаленные", Some(FolderRole::Trash)),
            folder("Спам", Some(FolderRole::Spam)),
            folder("Архив", None),
        ];
        assign_roles(&mut folders, |_| true);
        assert_eq!(folders[5].role, Some(FolderRole::Archive));
        assert_eq!(folders[1].role, Some(FolderRole::Sent));
    }

    /// A server with marks: a folder with a localized name stays a plain folder.
    #[test]
    fn a_marked_folder_keeps_its_role_against_a_localized_name() {
        let mut folders = vec![
            folder("INBOX", Some(FolderRole::Inbox)),
            folder("Archive", Some(FolderRole::Archive)),
            folder("Архив", None),
            folder("Sent", Some(FolderRole::Sent)),
            folder("Gesendet", None),
            folder("Papierkorb", None),
            folder("Trash", Some(FolderRole::Trash)),
        ];
        let before = folders.clone();
        assign_roles(&mut folders, |_| true);
        assert_eq!(folders, before);
    }

    /// No marks at all: the English name wins over the localized one, wherever it is listed.
    #[test]
    fn an_english_name_wins_over_a_localized_one() {
        let mut folders = vec![
            folder("Архив", None),
            folder("Archive", None),
            folder("Отправленные", None),
            folder("Sent Items", None),
            folder("Черновики", None),
        ];
        assign_roles(&mut folders, |_| true);
        assert_eq!(
            roles(&folders),
            [
                ("Архив", None),
                ("Archive", Some(FolderRole::Archive)),
                ("Отправленные", None),
                ("Sent Items", Some(FolderRole::Sent)),
                ("Черновики", Some(FolderRole::Drafts)),
            ]
        );
    }

    /// A localized name inside another folder is the person's own folder: no role. English
    /// names keep their rule.
    #[test]
    fn a_nested_folder_gets_no_localized_role() {
        let nested = |path: &str, name: &str| RemoteFolder {
            remote_id: path.into(),
            name: name.into(),
            role: None,
        };
        let mut folders = vec![
            nested("Work/Архив", "Архив"),
            nested("Work/Gesendet", "Gesendet"),
            nested("Work/Drafts", "Drafts"),
        ];
        assign_roles(&mut folders, |f| !f.remote_id.contains('/'));
        let got: Vec<_> = folders.iter().map(|f| f.role).collect();
        assert_eq!(got, [None, None, Some(FolderRole::Drafts)]);
    }

    /// Two localized names for one role: the first listed gets it, the other stays plain.
    #[test]
    fn one_folder_gets_each_role() {
        let mut folders = vec![folder("Корзина", None), folder("Удаленные", None)];
        assign_roles(&mut folders, |_| true);
        assert_eq!(
            roles(&folders),
            [("Корзина", Some(FolderRole::Trash)), ("Удаленные", None)]
        );
    }

    #[test]
    fn names_compare_without_case_width_or_extra_spaces() {
        for name in ["АРХИВ", " архив ", "Архив"] {
            assert_eq!(localized_role(name), Some(FolderRole::Archive), "{name:?}");
        }
        // Decomposed "ё" (е + U+0308) is the composed one.
        assert_eq!(localized_role("Удале\u{0308}нные"), Some(FolderRole::Trash));
        // Full-width Latin letters read as plain ones.
        assert_eq!(english_role("Ａｒｃｈｉｖｅ"), Some(FolderRole::Archive));
        assert_eq!(english_role("Sent   Items"), Some(FolderRole::Sent));
    }

    /// Names that are not a special folder stay plain: a word inside a longer name, a person's
    /// own folders.
    #[test]
    fn other_names_give_no_role() {
        for name in [
            "Архив 2023",
            "Work",
            "Projekte",
            "Rechnungen",
            "Архивы клиентов",
            "",
            "Входящие/Архив/2020",
            "Inbox",
        ] {
            assert_eq!(localized_role(name), None, "{name:?}");
        }
    }

    /// No name in the table is English (those come first) or in two roles.
    #[test]
    fn the_table_has_no_english_name_and_no_name_in_two_roles() {
        let mut seen = std::collections::HashMap::new();
        for (lang, role, names) in LOCALIZED {
            for name in *names {
                assert_eq!(english_role(name), None, "{lang}: {name:?} is English");
                if let Some(other) = seen.insert(normalize(name), *role) {
                    assert_eq!(other, *role, "{lang}: {name:?} has two roles");
                }
            }
        }
    }

    /// One name of each role in each language the table must cover, as the server lists it.
    #[test]
    fn every_language_has_its_names() {
        use FolderRole::*;
        for (name, role) in [
            ("Архив", Archive),
            ("Удаленные", Trash),
            ("Надіслані", Sent),
            ("Entwürfe", Drafts),
            ("Gelöschte Elemente", Trash),
            ("Brouillons", Drafts),
            ("Courrier indésirable", Spam),
            ("Papelera", Trash),
            ("Archivio", Archive),
            ("Cestino", Trash),
            ("Lixeira", Trash),
            ("Arquivo", Archive),
            ("Verzonden", Sent),
            ("Archief", Archive),
            ("Wysłane", Sent),
            ("Kosz", Trash),
            ("Odeslané", Sent),
            ("Archiv", Archive),
            ("İstenmeyen", Spam),
            ("Arşiv", Archive),
            ("Skickat", Sent),
            ("Arkiv", Archive),
            ("已发送", Sent),
            ("垃圾郵件", Spam),
            ("归档", Archive),
            ("送信済み", Sent),
            ("アーカイブ", Archive),
            ("보낸 편지함", Sent),
            ("보관함", Archive),
            ("\u{200F}ארכיון", Archive),
        ] {
            assert_eq!(localized_role(name), Some(role), "{name:?}");
        }
    }

    #[test]
    fn survives_any_name() {
        for name in ["\u{0}", "\u{FEFF}архив", "ǅ", "\u{1F4E5}", "İ", "ß"] {
            let mut folders = vec![folder(name, None)];
            assign_roles(&mut folders, |_| true);
        }
    }
}
