// SPDX-License-Identifier: EUPL-1.2
//! Named server rows in Phoenix's virtual list. Keep the native row, its
//! hover region, selection pill, menu, drag listeners and focus target.
use std::{
    cell::Cell, collections::HashMap,
    sync::{Arc, Mutex, PoisonError, atomic::{AtomicBool, Ordering}},
};
use serde::Deserialize;
use crate::{
    gpui::{self, gpui_px, RawAnyElement, Style},
    mana_theme::{color_to_hsla, sunbird_palette},
    views,
};

#[derive(Deserialize, PartialEq, Eq)]
struct Label {
    name: String,
    badge: String,
    muted: bool,
}
#[derive(Deserialize, PartialEq, Eq)]
struct Labels {
    guilds: HashMap<u64,Label>,
    folders: HashMap<u64,String>,
    dms: HashMap<u64,Label>,
}

#[derive(PartialEq, Eq)]
pub(crate) struct Rows {
    width: u16,
    height: u16,
    icons: bool,
    badges: bool,
    labels: Labels,
}

impl Rows {
    pub fn parse(data: &str) -> Option<Self> {
        if data.len() > 2_097_152 {return None;}
        let (width,height,icons,badges,labels): (u16,u16,bool,bool,Labels) = serde_json::from_str(data).ok()?;
        Some(Self {width:width.clamp(80,480),height:height.clamp(16,80),icons,badges,labels})
    }
}

static ROWS: Mutex<Option<Arc<Rows>>> = Mutex::new(None);
static WANTED: AtomicBool = AtomicBool::new(false);
static INSTALLED: AtomicBool = AtomicBool::new(false);
thread_local! {
    static SELECTED: Cell<Option<u64>> = const {Cell::new(None)};
}

pub fn select(id:Option<u64>) { SELECTED.set(id); }
pub fn ready() -> bool {
    super::supported() && crate::folder_column::ready_for_row() && crate::sidebar::ready()
        && crate::mana_theme::is_supported() && crate::folder_toggle::ready()
}
pub fn wanted() -> bool { WANTED.load(Ordering::Acquire) && super::supported() }
pub fn active() -> bool { INSTALLED.load(Ordering::Acquire) }
pub fn installed(on:bool) { INSTALLED.store(on,Ordering::Release); }

pub fn enable(rows: Option<Arc<Rows>>) {
    let mut slot = ROWS.lock().unwrap_or_else(PoisonError::into_inner);
    if *slot == rows {return;}
    let changed = slot.is_some() != rows.is_some();

    *slot=rows;
    WANTED.store(slot.is_some(), Ordering::Release);
    drop(slot);
    if changed {crate::mana_theme::request_apply();}
    crate::server_list::remeasure();
    crate::accessories::invalidate_discord_windows();
}

fn rows() -> Option<Arc<Rows>> {
    ROWS.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

pub fn extra_width() -> f32 {
    if !active() {return 0.0;}
    let Some(rows)=rows() else { return 0.0; };
    (f32::from(rows.width) - native_width()).max(0.0)
}

fn native_width() -> f32 {
    crate::sidebar::rail_width().unwrap_or(73.0) - 1.0
}

// Only the list's own boxes and its named buttons need work. Avoid building
// selector paths or walking unrelated subtrees on each layout call.
pub(super) unsafe fn layout(window:usize, div:*mut u8) {
    let Some(found)=super::FOUND.get() else {return};
    // SAFETY: the live window handed to the container layout hook.
    let Some(stack)=(unsafe{found.stack(window)}) else {return};
    let Some((last,name))=(0..stack.len()).rev().find_map(|i|stack.name(i).map(|name|(i,name))) else {return};
    let wrapper = matches!(name,b"rail-list"|b"folder-items");
    if !wrapper && name!=b"rail-nav" && !matches!(name,b"guild"|b"home"|b"folder"|b"dm") && !name.starts_with(b"rail-"){return;}
    let parent = (0..last).rev().find_map(|i| stack.name(i));
    if !wrapper && name!=b"rail-nav" && !matches!(parent, Some(b"rail-list"|b"folder-items")) {return;}
    // SAFETY: div is live and its ID, if present, is last on the stack.
    let Some(interactivity)=(unsafe {views::interactivity(div)}) else {return};
    let interactivity = interactivity as *mut u8;
    let named=unsafe { *interactivity.add(found.layout.element_id) != 0xff };
    if (!named || last+1!=stack.len()) && !wrapper {return;}
    let Some(rows)=rows() else {return};
    let native=native_width();
    let width=f32::from(rows.width).max(native);
    let height=f32::from(rows.height);
    // SAFETY: this is the current Div's live Interactivity.
    let Some(s)=(unsafe{super::layout::base_style(interactivity)}) else {return};
    if wrapper || name==b"rail-nav" {
        if name==b"rail-list" && pixels(&s,1)==Some(1.) {
            s.length(s.at.size[0],gpui_px(width-24.));
        }
        let column = s.read::<u8>(s.at.flex_direction)==Some(1);
        if name==b"rail-list" && !named && column && let Some(px)=pixels(&s,0)
            && px>0. && px<native {
            s.length(s.at.size[0],gpui_px(width-native+px));
            // The folder's original icon-shaped backdrop sits behind the
            // child rows. Keep its transition and make the fill transparent.
            unsafe {
                for child in views::children(div).into_iter().flatten() {
                    if let Some(child)=views::root_div(child) {
                        gpui::restyle(child,|s|{
                            if s.read::<u8>(s.at.position)==Some(gpui::POSITION_ABSOLUTE) {
                                s.float(s.at.opacity,0.);
                            }
                        });
                    }
                }
            }
        }
        if name==b"folder-items" && !named && s.read::<u8>(s.at.flex_direction)==Some(1) {
            s.length(s.at.size[0],gpui_px(width));
            s.lengths(&s.at.gap,gpui_px(4.));
            // 3px bottom padding visually separates open folders from the next row
            // and keeps any 1-child folder's height odd (2*h + 11), never colliding
            // with Phoenix's even cached guild leaf heights (46 / 48 / 50px).
            s.length(s.at.padding[2],gpui_px(3.));
        }
        if pixels(&s,0)==Some(native) {
            s.length(s.at.size[0],gpui_px(width));
            s.float(s.at.flex_shrink,0.);
            let top=s.read::<u64>(s.at.padding[0]).and_then(crate::rail_row::pixels);
            if name==b"rail-list" && !named && top.is_some_and(|px| px>0.) {
                s.length(s.at.padding[0],gpui_px(4.));
            }
            if name==b"folder-items" && !named && pixels(&s,1).is_some() {
                s.length(s.at.size[1],gpui_px(height));
                s.length(s.at.max_size[1],gpui_px(height));
            }
        }
        return;
    }
    let id=stack.number(last);
    let selected=SELECTED.get();
    let folder=parent==Some(b"folder-items");
    let guild=name==b"guild";
    let label=match name {
        b"guild"=>id.and_then(|id|rows.labels.guilds.get(&id)),
        b"dm"|b"rail-dm"=>id.and_then(|id|rows.labels.dms.get(&id)),
        _=>None,
    };
    let (title,symbol)=match name {
        b"guild" => (label.map_or("Server",|v| v.name.as_str()),"#"),
        b"folder" => (id.and_then(|i|rows.labels.folders.get(&i)).map_or("Folder",String::as_str),"▸"),
        b"home" => ("Home","⌂"),
        b"dm"|b"rail-dm" => (label.map_or("Direct message",|v|v.name.as_str()),"@"),
        b"rail-add" => ("Add a Server","+"),
        b"rail-discover" => ("Discover","◈"),
        b"rail-notifications" => ("Notifications","•"),
        b"rail-favorites" => ("Favorites","★"),
        b"rail-download" => ("Download Apps","↓"),
        b"rail-unavailable-guilds" => ("Unavailable servers","!"),
        b"rail-pending-folder"|b"rail-pending-guild" => ("Pending applications","…"),
        _=>return,
    };
    let highlighted = (guild && id.is_some() && selected==id) || (name==b"home" && selected.is_none());
    let palette=sunbird_palette();
    let color = if label.is_some_and(|s|s.muted) && !highlighted {palette.text_muted} else {palette.text};
    let font=(height*0.68).min(14.);
    let icon_size=if height>=30. {24} else if height>=24. {20} else {16};
    let left=8.;
    let row_width=if folder {width-26.} else {width-12.};
    let Some(mut line)=gpui::h_row(7.,false) else {return};
    gpui::style_div(&mut line,|s|{
        s.set(s.at.position,gpui::POSITION_ABSOLUTE);
        s.length(s.at.inset[3],gpui_px(left));
        s.length(s.at.inset[0],gpui_px(0.));
        s.length(s.at.size[0],gpui_px((row_width-left-8.).max(1.)));
        s.length(s.at.size[1],gpui_px(height));
        s.set(s.at.align_items,4);
        s.set(s.at.overflow_x,gpui::OVERFLOW_HIDDEN);
        s.set(s.at.overflow_y,gpui::OVERFLOW_HIDDEN);
    });
    let dot = || gpui::text_line(symbol,color_to_hsla(palette.accent,None),font+2.,Some(600.));
    if !guild || rows.icons {
        let icon=if guild {id.and_then(|i|crate::server_icon::div(i,icon_size)).or_else(dot)} else {
            let path=match name {
                b"folder"=>Some("icons/Folder.svg"),
                b"home"=>Some("icons/Home.svg"),
                b"rail-add"=>Some("icons/PlusSmall.svg"),
                b"rail-discover"=>Some("icons/Compass.svg"),
                _=>None,
            };
            path.and_then(|path|{
                let mut icon=gpui::svg_any(path,gpui_px(font+3.),color_to_hsla(palette.text_muted,None))?;
                let mut div=gpui::h_row(0.,false)?;
                gpui::style_div(&mut div,|s|s.set(s.at.justify_content,4));
                gpui::push_any(&mut div,&mut icon).then_some(div)
            }).or_else(dot)
        };
        if let Some(mut icon)=icon {
            gpui::style_div(&mut icon,|s|{
                s.length(s.at.size[0],gpui_px(icon_size as f32));
                s.float(s.at.flex_shrink,0.);
                s.set(s.at.align_items,4);
            });
            line=gpui::push_div(line,icon);
        }
    }
    if rows.badges && let Some(label)=label && !label.badge.is_empty()
        && let Some(badge)=gpui::text_line(&label.badge,color_to_hsla(palette.accent,None),font,Some(600.)) {
        line=gpui::push_div(line,badge);
    }
    let Some(mut text)=gpui::text_line(title,color_to_hsla(color,None),font,Some(if highlighted {600.}else{500.})) else {return};
    gpui::style_div(&mut text,Style::clip_name_suffix);
    let Some(line)=gpui::div_any(gpui::push_div(line,text)) else {return};
    s.length(s.at.size[0],gpui_px(row_width));
    s.float(s.at.flex_shrink,0.);
    if folder {s.length(s.at.inset[3],gpui_px(20.));}
    s.length(s.at.size[1],gpui_px(height));
    s.length(s.at.max_size[1],gpui_px(height));
    s.lengths(&s.at.corner_radii,gpui_px(5.));
    s.solid_background(if highlighted {color_to_hsla(palette.accent,Some(0.32))} else {color_to_hsla(palette.text,Some(0.065))});
    // SAFETY: children are unlaid out. Release the children slice before
    // appending the line because the SmallVec may move.
    unsafe {
        super::layout::row_hover(interactivity,palette.bg_surface.mix(palette.text,0.12));
        hide_face(div);
        views::fill(div,Vec::<RawAnyElement>::new(),vec![line],false);
    }
}

fn pixels(s:&Style,axis:usize)->Option<f32> {
    s.read::<u64>(s.at.size[axis]).and_then(crate::rail_row::pixels)
}

unsafe fn hide_face(div:*mut u8) {
    // SAFETY: only native Div children of the live button are restyled.
    unsafe {
        for child in views::children(div).into_iter().flatten() {
            if let Some(child)=views::root_div(child) {
                gpui::restyle(child,|s|{
                    if let Some(px)=pixels(s,0) && px>=20. && pixels(s,1)==Some(px) {
                        s.set(s.at.display,gpui::DISPLAY_NONE);
                    }
                });
            }
        }
    }
}

// Phoenix caches a server view as a leaf box. Even when its contents have
// changed, that box reserves one icon's height and centers a 72px tile.
pub(super) unsafe fn cached(window:usize,style:*mut u8,in_div:bool) {
    let Some(found)=super::FOUND.get() else {return};
    let size=found.nodes.style.size;
    // SAFETY: the layout request's full Style, at Sunbird's size offsets.
    let px=|at|crate::rail_row::pixels(unsafe{style.add(at).cast::<u64>().read_unaligned()});
    let (Some(w),Some(h))=(px(size[0]),px(size[1])) else {return};
    if w!=native_width() {return;}
    // SAFETY: window lives for this layout request.
    let Some(stack)=(unsafe{found.stack(window)}) else {return};
    let parent=(0..stack.len()).rev().find_map(|i|stack.name(i));
    let Some(rows)=rows() else {return};
    let width=f32::from(rows.width).max(w);
    match (parent, in_div) {
        (Some(b"folder-items"), true) if (h - 40.0).abs() < 0.5 => {
            // SAFETY: same two fields we just read, owned by this layout request.
            unsafe {
                style.add(size[0]).cast::<u64>().write_unaligned(gpui_px(width));
                style.add(size[1]).cast::<u64>().write_unaligned(gpui_px(f32::from(rows.height)));
            }
        }
        (Some(b"rail-list"), false) => {
            // Phoenix's three UI densities pair rail widths (64, 72, 80) with
            // cached top-level guild leaf heights (46, 48, 50).
            let native_guild_h = 40.0 + (w - 40.0) * 0.25;
            // Widen every cached rail-list item box; only rewrite height for the cached guild leaf.
            unsafe {
                style.add(size[0]).cast::<u64>().write_unaligned(gpui_px(width));
                if (h - native_guild_h).abs() < 0.5 {
                    style.add(size[1]).cast::<u64>().write_unaligned(gpui_px(f32::from(rows.height) + 4.0));
                }
            }
        }
        _ => {}
    }
}
