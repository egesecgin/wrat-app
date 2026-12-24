//! The window's icons: line drawings on a 20 point grid, tinted by whoever
//! uses them.

use rune::Icon;

macro_rules! line {
    ($name:ident, $id:literal, $body:literal) => {
        pub(super) static $name: Icon = Icon {
            name: $id,
            view: 20.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        };
    };
}

macro_rules! solid {
    ($name:ident, $id:literal, $body:literal) => {
        pub(super) static $name: Icon = Icon {
            name: $id,
            view: 20.0,
            body: concat!(r#"<g fill="currentColor">"#, $body, "</g>"),
        };
    };
}

line!(
    MIC,
    "wrat-mic",
    r#"<rect x="7.25" y="2.5" width="5.5" height="9.5" rx="2.75"/><path d="M4.5 9.5C4.5 12.5 7 14.75 10 14.75C13 14.75 15.5 12.5 15.5 9.5"/><path d="M10 14.75V17.5"/>"#
);
line!(
    CLOCK,
    "wrat-clock",
    r#"<circle cx="10" cy="10" r="7.25"/><path d="M10 5.75V10L12.75 11.75"/>"#
);
line!(
    LOOK,
    "wrat-look",
    r#"<circle cx="7.5" cy="8" r="4.75"/><circle cx="12.5" cy="8" r="4.75"/><circle cx="10" cy="12.25" r="4.75"/>"#
);
line!(
    SPEECH,
    "wrat-speech",
    r#"<path d="M2.75 8.5V11.5"/><path d="M6.4 5.5V14.5"/><path d="M10 2.75V17.25"/><path d="M13.6 6V14"/><path d="M17.25 8.5V11.5"/>"#
);
line!(
    KEYS,
    "wrat-keys",
    r#"<rect x="2.25" y="5" width="15.5" height="10.5" rx="2"/><path d="M5.5 8.25H5.6"/><path d="M8.5 8.25H8.6"/><path d="M11.5 8.25H11.6"/><path d="M14.5 8.25H14.6"/><path d="M6.75 12.25H13.25"/>"#
);
line!(
    PEN,
    "wrat-pen",
    r#"<path d="M3.25 16.75L4 13.25L13.25 4C14 3.25 15.25 3.25 16 4C16.75 4.75 16.75 6 16 6.75L6.75 16L3.25 16.75Z"/><path d="M11.75 5.5L14.5 8.25"/>"#
);
line!(
    LOCK,
    "wrat-lock",
    r#"<rect x="4" y="8.75" width="12" height="8.5" rx="2"/><path d="M6.75 8.75V6C6.75 4.2 8.2 2.75 10 2.75C11.8 2.75 13.25 4.2 13.25 6V8.75"/>"#
);
line!(
    GLOBE,
    "wrat-globe",
    r#"<circle cx="10" cy="10" r="7.25"/><path d="M2.75 10H17.25"/><path d="M10 2.75C12.2 4.7 13.25 7.2 13.25 10C13.25 12.8 12.2 15.3 10 17.25C7.8 15.3 6.75 12.8 6.75 10C6.75 7.2 7.8 4.7 10 2.75Z"/>"#
);
line!(
    INFO,
    "wrat-info",
    r#"<circle cx="10" cy="10" r="7.25"/><path d="M10 9.25V13.75"/><path d="M10 6.4H10.05"/>"#
);
line!(
    PEOPLE,
    "wrat-people",
    r#"<circle cx="7.25" cy="7" r="2.9"/><path d="M2.25 16.25C2.25 13.5 4.5 11.9 7.25 11.9C10 11.9 12.25 13.5 12.25 16.25"/><path d="M12.75 4.4C14.1 4.6 15.1 5.7 15.1 7C15.1 8.3 14.1 9.4 12.75 9.6"/><path d="M14.5 12.2C16.4 12.7 17.75 14.2 17.75 16.25"/>"#
);
line!(
    BUBBLE,
    "wrat-bubble",
    r#"<path d="M4.75 3.25H15.25C16.6 3.25 17.5 4.15 17.5 5.5V11.5C17.5 12.85 16.6 13.75 15.25 13.75H9.5L5.75 16.75V13.75H4.75C3.4 13.75 2.5 12.85 2.5 11.5V5.5C2.5 4.15 3.4 3.25 4.75 3.25Z"/><path d="M6.25 7.1H13.75"/><path d="M6.25 10H11"/>"#
);
line!(
    FILE,
    "wrat-file",
    r#"<path d="M5.75 2.75H11.25L15.5 7V15.5C15.5 16.6 14.85 17.25 13.75 17.25H5.75C4.65 17.25 4 16.6 4 15.5V4.5C4 3.4 4.65 2.75 5.75 2.75Z"/><path d="M11 3V7.25H15.25"/>"#
);
line!(
    COPY,
    "wrat-copy",
    r#"<rect x="7" y="7" width="10" height="10" rx="2"/><path d="M13 7V5C13 3.75 12.25 3 11 3H5C3.75 3 3 3.75 3 5V11C3 12.25 3.75 13 5 13H7"/>"#
);
line!(
    CHECK,
    "wrat-check",
    r#"<path d="M4 10.5L8.25 14.75L16 5.75"/>"#
);
line!(DOWN, "wrat-down", r#"<path d="M5.5 8L10 12.5L14.5 8"/>"#);
line!(RIGHT, "wrat-right", r#"<path d="M8 5.5L12.5 10L8 14.5"/>"#);
line!(
    SEARCH,
    "wrat-search",
    r#"<circle cx="8.75" cy="8.75" r="5.5"/><path d="M13 13L17 17"/>"#
);
line!(
    CROSS,
    "wrat-cross",
    r#"<path d="M5.5 5.5L14.5 14.5"/><path d="M14.5 5.5L5.5 14.5"/>"#
);
line!(
    FOLDER,
    "wrat-folder",
    r#"<path d="M2.75 6C2.75 4.75 3.5 4 4.75 4H7.75L9.75 6.25H15.25C16.5 6.25 17.25 7 17.25 8.25V14C17.25 15.25 16.5 16 15.25 16H4.75C3.5 16 2.75 15.25 2.75 14V6Z"/>"#
);
line!(
    WARN,
    "wrat-warn",
    r#"<path d="M10 3.25L17.5 16.25H2.5L10 3.25Z"/><path d="M10 8.25V11.75"/><path d="M10 13.9H10.05"/>"#
);
line!(
    POINTER,
    "wrat-pointer",
    r#"<path d="M4.5 3.5L16 8.75L11 10.75L9 15.75L4.5 3.5Z"/>"#
);
solid!(
    PAUSE,
    "wrat-pause",
    r#"<rect x="5" y="4" width="3.5" height="12" rx="1"/><rect x="11.5" y="4" width="3.5" height="12" rx="1"/>"#
);
