// SPDX-License-Identifier: AGPL-3.0-or-later
//! What makes apps feel at home on a desktop: how the pointer looks, dragging things from one window to another,
//! pasting with the middle button, dialogs that have to be answered first, and apps that bring a window forward or
//! keep the screen on.

use super::*;
use wayland_protocols::wp::cursor_shape::v1::server::{
    wp_cursor_shape_device_v1::{self, WpCursorShapeDeviceV1},
    wp_cursor_shape_manager_v1::{self, WpCursorShapeManagerV1},
};
use wayland_protocols::wp::idle_inhibit::zv1::server::{
    zwp_idle_inhibit_manager_v1::{self, ZwpIdleInhibitManagerV1},
    zwp_idle_inhibitor_v1::{self, ZwpIdleInhibitorV1},
};
use wayland_protocols::wp::primary_selection::zv1::server::{
    zwp_primary_selection_device_manager_v1::{self, ZwpPrimarySelectionDeviceManagerV1},
    zwp_primary_selection_device_v1::{self, ZwpPrimarySelectionDeviceV1},
    zwp_primary_selection_offer_v1::{self, ZwpPrimarySelectionOfferV1},
    zwp_primary_selection_source_v1::{self, ZwpPrimarySelectionSourceV1},
};
use wayland_protocols::xdg::activation::v1::server::{
    xdg_activation_token_v1::{self, XdgActivationTokenV1},
    xdg_activation_v1::{self, XdgActivationV1},
};
use wayland_protocols::xdg::dialog::v1::server::{
    xdg_dialog_v1::{self, XdgDialogV1},
    xdg_wm_dialog_v1::{self, XdgWmDialogV1},
};
use wayland_server::protocol::wl_data_device_manager::DndAction;

pub(super) fn offer(dh: &DisplayHandle) {
    dh.create_global::<State, WpCursorShapeManagerV1, ()>(1, ());
    dh.create_global::<State, ZwpPrimarySelectionDeviceManagerV1, ()>(1, ());
    dh.create_global::<State, XdgActivationV1, ()>(1, ());
    dh.create_global::<State, XdgWmDialogV1, ()>(1, ());
    dh.create_global::<State, ZwpIdleInhibitManagerV1, ()>(1, ());
}
bind!(
    WpCursorShapeManagerV1,
    ZwpPrimarySelectionDeviceManagerV1,
    XdgActivationV1,
    XdgWmDialogV1,
    ZwpIdleInhibitManagerV1
);

type Types = Mutex<Vec<String>>;

#[derive(Default)]
pub(super) struct Extras {
    drag: Option<Drag>,
    /// What the sources of drags allow to be done with their things.
    actions: HashMap<ObjectId, DndAction>,
    /// What was marked last, for the middle button, and who wants to know.
    marked: Option<ZwpPrimarySelectionSourceV1>,
    marks: Vec<ZwpPrimarySelectionDeviceV1>,
    /// Permissions to come to the front, for whoever had it when they asked.
    tokens: Vec<String>,
    /// The surfaces that want the screen to stay on, as long as they can be seen.
    awake: Vec<(ZwpIdleInhibitorV1, ObjectId)>,
}

// --- how the pointer looks ------------------------------------------------

/// How an app wants the pointer to look.
pub enum Look {
    Shape(Shape),
    /// Its own picture, and which point of it points.
    Picture(Surface, (i32, i32)),
}

#[derive(Default)]
pub(super) struct Pointing {
    /// Counts the changes.
    n: u32,
    shape: Shape,
    picture: Option<(ObjectId, (i32, i32))>,
}
impl Pointing {
    pub fn set(&mut self, s: Shape) {
        if self.picture.is_some() || self.shape != s {
            (self.shape, self.picture) = (s, None);
            self.n += 1;
        }
    }
    pub fn picture(&mut self, id: ObjectId, hot: (i32, i32)) {
        let new = Some((id, hot));
        if self.picture != new {
            self.picture = new;
            self.n += 1;
        }
    }
    pub fn is(&self, id: &ObjectId) -> bool {
        self.picture.as_ref().is_some_and(|p| p.0 == *id)
    }
    /// A surface has a new picture.
    pub fn drew(&mut self, id: &ObjectId) {
        self.n += self.is(id) as u32;
    }
}

impl State {
    /// How the pointer should look over the app that it is on. The number changes with it.
    pub fn look_number(&self) -> u32 {
        self.look.n
    }
    pub fn look(&self) -> Look {
        let Some((id, hot)) = &self.look.picture else {
            return Look::Shape(self.look.shape);
        };
        let size = self.surfs.get(id).map_or((0, 0), |s| s.size());
        if size.0 <= 0 || size.1 <= 0 {
            return Look::Shape(Shape::Hidden);
        }
        let k = self.k;
        let mut s = Surface::new(k.pixels(size.0), k.pixels(size.1));
        self.blit_over(&mut s, id);
        Look::Picture(s, (k.pixels(hot.0), k.pixels(hot.1)))
    }
    /// A surface by itself, with what is see-through in it.
    fn blit_over(&self, on: &mut Surface, id: &ObjectId) {
        let Some(s) = self.surfs.get(id) else { return };
        let Some(p) = s.buffer.as_ref().and_then(|b| b.data::<Picture>()) else {
            return;
        };
        let mut own = p.copy();
        if let Source::Chip(b) = &p.source {
            let (all, part) = (own.bounds(), [0.0, 0.0, p.w as f64, p.h as f64]);
            own.clear(all, 0);
            self.fetch(&mut own, b, all, all, part);
        }
        let all = on.bounds();
        if (own.w, own.h) == (on.w, on.h) {
            on.draw(&own, all, 0, 0, 1.0);
        } else {
            on.draw(&own.resized(on.w, on.h), all, 0, 0, 1.0);
        }
    }
    /// Whether this pointer belongs to the app that the pointer is on. Only that one says how it looks.
    pub(super) fn points(&self, pointer: &ObjectId) -> bool {
        self.over
            .as_ref()
            .is_some_and(|o| o.same_client_as(pointer))
    }
    /// A surface is gone.
    pub(super) fn lost(&mut self, id: &ObjectId) {
        if self.look.is(id) {
            self.look.set(Shape::Arrow);
        }
        if self.over.as_ref() == Some(id) {
            (self.over, self.grab) = (None, false);
        }
        if self.active.as_ref() == Some(id) {
            self.active = None;
        }
        if let Some(d) = &mut self.extras.drag
            && d.over.as_ref() == Some(id)
        {
            (d.over, d.offer, d.wanted) = (None, None, false);
        }
    }
}

impl Dispatch<WpCursorShapeManagerV1, ()> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &WpCursorShapeManagerV1,
        r: wp_cursor_shape_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        match r {
            wp_cursor_shape_manager_v1::Request::GetPointer {
                cursor_shape_device,
                pointer,
            } => drop(init.init(cursor_shape_device, Some(pointer.id()))),
            // There are no pens here, but the object has to be.
            wp_cursor_shape_manager_v1::Request::GetTabletToolV2 {
                cursor_shape_device,
                ..
            } => drop(init.init(cursor_shape_device, None)),
            _ => {}
        }
    }
}
impl Dispatch<WpCursorShapeDeviceV1, Option<ObjectId>> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &WpCursorShapeDeviceV1,
        r: wp_cursor_shape_device_v1::Request,
        pointer: &Option<ObjectId>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        use wp_cursor_shape_device_v1::Shape as S;
        let wp_cursor_shape_device_v1::Request::SetShape { shape, .. } = r else {
            return;
        };
        if !pointer.as_ref().is_some_and(|p| st.points(p)) || st.extras.drag.is_some() {
            return;
        }
        st.look.set(match shape.into_result() {
            Ok(S::Pointer | S::Grab | S::Grabbing) => Shape::Hand,
            Ok(S::Text | S::VerticalText) => Shape::Text,
            Ok(S::Crosshair | S::Cell) => Shape::Cross,
            Ok(S::Move | S::AllScroll) => Shape::Move,
            Ok(S::Wait | S::Progress) => Shape::Wait,
            Ok(S::NoDrop | S::NotAllowed) => Shape::No,
            Ok(S::EResize | S::WResize | S::EwResize | S::ColResize) => Shape::Wide,
            Ok(S::NResize | S::SResize | S::NsResize | S::RowResize) => Shape::High,
            Ok(S::NwResize | S::SeResize | S::NwseResize) => Shape::Falling,
            Ok(S::NeResize | S::SwResize | S::NeswResize) => Shape::Rising,
            _ => Shape::Arrow,
        });
    }
}

// --- dragging things ----------------------------------------------------------

struct Drag {
    source: Option<WlDataSource>,
    /// The app it began in. Without a source, it is nobody else's business.
    from: ObjectId,
    over: Option<ObjectId>,
    offer: Option<WlDataOffer>,
    /// What is under it takes it, and what would be done with it.
    wanted: bool,
    action: DndAction,
}

impl State {
    pub(super) fn drag_starts(&mut self, source: Option<WlDataSource>, from: ObjectId) {
        if !self.grab && self.fingers.is_empty() {
            return;
        }
        self.pointer_away();
        self.fingers_away();
        self.look.set(Shape::Move);
        self.extras.drag = Some(Drag {
            source,
            from,
            over: None,
            offer: None,
            wanted: false,
            action: DndAction::empty(),
        });
    }
    pub(super) fn dragging(&self) -> bool {
        self.extras.drag.is_some()
    }
    /// Something that is dragged is here now. False when nothing is.
    pub(super) fn dragged(&mut self, x: f32, y: f32) -> bool {
        let Some(d) = &self.extras.drag else {
            return false;
        };
        let hit = self
            .under(x, y)
            .filter(|h| d.source.is_some() || h.0.same_client_as(&d.from));
        let k = self.k.get();
        let at = hit.as_ref().map_or((0.0, 0.0), |h| {
            ((x - h.1.0) as f64 / k, (y - h.1.1) as f64 / k)
        });
        let on = hit.map(|h| h.0);
        if d.over == on {
            if let Some(o) = &on {
                let t = now();
                for v in self.devices.iter().filter(|v| v.id().same_client_as(o)) {
                    v.motion(t, at.0, at.1);
                }
            }
            return true;
        }
        self.drag_leaves();
        let serial = self.serial();
        let Some(id) = on else { return true };
        let Some(s) = self.surfs.get(&id) else {
            return true;
        };
        let source = self.extras.drag.as_ref().and_then(|d| d.source.clone());
        let mut last = None;
        for v in self.devices.iter().filter(|v| v.id().same_client_as(&id)) {
            let offer = source.as_ref().and_then(|src| {
                let c = v.client()?;
                let copied = Copied::App(src.clone());
                let kinds = copied.kinds();
                let o = c
                    .create_resource::<WlDataOffer, Copied, State>(&self.dh, v.version(), copied)
                    .ok()?;
                v.data_offer(&o);
                kinds.into_iter().for_each(|m| o.offer(m));
                if o.version() >= 3 {
                    o.source_actions(self.allowed(src));
                }
                Some(o)
            });
            v.enter(serial, &s.res, at.0, at.1, offer.as_ref());
            last = offer.or(last);
        }
        if let Some(d) = &mut self.extras.drag {
            // Its own things an app takes without a word.
            (d.over, d.wanted) = (Some(id), source.is_none());
            (d.offer, d.action) = (last, DndAction::empty());
        }
        true
    }
    /// What may be done with the things of this source.
    fn allowed(&self, src: &WlDataSource) -> DndAction {
        let a = self.extras.actions.get(&src.id()).copied();
        a.unwrap_or(DndAction::Copy)
    }
    fn drag_leaves(&mut self) {
        let Some(d) = &mut self.extras.drag else {
            return;
        };
        d.offer = None;
        if let Some(o) = d.over.take() {
            for v in self.devices.iter().filter(|v| v.id().same_client_as(&o)) {
                v.leave();
            }
        }
    }
    /// It is let go. False when nothing was dragged.
    pub(super) fn drops(&mut self) -> bool {
        let Some(d) = &self.extras.drag else {
            return false;
        };
        let new = d.offer.as_ref().is_some_and(|o| o.version() >= 3);
        let taken = d.over.is_some() && d.wanted && !(new && d.action.is_empty());
        if taken {
            let over = d.over.as_ref();
            for v in
                (self.devices.iter()).filter(|v| over.is_some_and(|o| v.id().same_client_as(o)))
            {
                v.drop();
            }
            if let Some(s) = d.source.as_ref().filter(|s| s.version() >= 3) {
                s.dnd_drop_performed();
            }
        } else if let Some(s) = &d.source {
            s.cancelled();
        }
        self.drag_leaves();
        self.extras.drag = None;
        self.grab = false;
        self.look.set(Shape::Arrow);
        true
    }
    /// What the app under it says to what is dragged.
    pub(super) fn drag_answer(&mut self, o: &WlDataOffer, r: wl_data_offer::Request) {
        let source = match o.data::<Copied>() {
            Some(Copied::App(s)) if s.is_alive() => s.clone(),
            _ => return,
        };
        if let wl_data_offer::Request::Finish = r {
            self.extras.actions.remove(&source.id());
            if source.version() >= 3 {
                source.dnd_finished();
            }
            return;
        }
        let may = self.allowed(&source);
        let Some(d) = self.extras.drag.as_mut() else {
            return;
        };
        if d.offer.as_ref() != Some(o) {
            return;
        }
        match r {
            wl_data_offer::Request::Accept { mime_type, .. } => {
                d.wanted = mime_type.is_some();
                source.target(mime_type);
            }
            wl_data_offer::Request::SetActions {
                dnd_actions,
                preferred_action,
            } => {
                let both = may & dnd_actions.into_result().unwrap_or(DndAction::empty());
                let first = both & preferred_action.into_result().unwrap_or(DndAction::empty());
                let one = [DndAction::Copy, DndAction::Move, DndAction::Ask];
                let pick = |from: DndAction| one.into_iter().find(|a| from.contains(*a));
                let action = pick(first)
                    .or_else(|| pick(both))
                    .unwrap_or(DndAction::empty());
                if d.action != action {
                    d.action = action;
                    o.action(action);
                    if source.version() >= 3 {
                        source.action(action);
                    }
                }
            }
            _ => {}
        }
    }
    pub(super) fn drag_allows(&mut self, src: &WlDataSource, a: DndAction) {
        self.extras.actions.insert(src.id(), a);
    }
    pub(super) fn source_gone(&mut self, src: &WlDataSource) {
        self.extras.actions.remove(&src.id());
        let ours = |d: &Drag| d.source.as_ref() == Some(src);
        if self.extras.drag.as_ref().is_some_and(ours) {
            self.drag_leaves();
            self.extras.drag = None;
            self.grab = false;
            self.look.set(Shape::Arrow);
        }
    }
}

// --- pasting with the middle button --------------------------------------------

impl State {
    pub(super) fn offer_marked(&self) {
        let Some(f) = self.focus.as_ref() else { return };
        let src = self.extras.marked.as_ref().filter(|s| s.is_alive());
        for d in (self.extras.marks.iter()).filter(|d| d.id().same_client_as(f)) {
            let Some(src) = src else {
                d.selection(None);
                continue;
            };
            let Some(c) = d.client() else { continue };
            let made = c.create_resource::<ZwpPrimarySelectionOfferV1, _, State>(
                &self.dh,
                d.version(),
                src.clone(),
            );
            if let Ok(o) = made {
                d.data_offer(&o);
                let kinds = src
                    .data::<Types>()
                    .and_then(|m| m.lock().ok().map(|m| m.clone()));
                kinds.into_iter().flatten().for_each(|m| o.offer(m));
                d.selection(Some(&o));
            }
        }
    }
}
impl Dispatch<ZwpPrimarySelectionDeviceManagerV1, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &ZwpPrimarySelectionDeviceManagerV1,
        r: zwp_primary_selection_device_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        use zwp_primary_selection_device_manager_v1::Request;
        match r {
            Request::CreateSource { id } => drop(init.init(id, Types::default())),
            Request::GetDevice { id, .. } => {
                let d = init.init(id, ());
                st.extras.marks.push(d);
            }
            _ => {}
        }
    }
}
impl Dispatch<ZwpPrimarySelectionSourceV1, Types> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &ZwpPrimarySelectionSourceV1,
        r: zwp_primary_selection_source_v1::Request,
        types: &Types,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        use zwp_primary_selection_source_v1::Request;
        if let (Request::Offer { mime_type }, Ok(mut t)) = (r, types.lock()) {
            t.push(mime_type);
        }
    }
    fn destroyed(st: &mut State, _: ClientId, s: &ZwpPrimarySelectionSourceV1, _: &Types) {
        if st.extras.marked.as_ref() == Some(s) {
            st.extras.marked = None;
        }
    }
}
impl Dispatch<ZwpPrimarySelectionDeviceV1, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        d: &ZwpPrimarySelectionDeviceV1,
        r: zwp_primary_selection_device_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let zwp_primary_selection_device_v1::Request::SetSelection { source, .. } = r {
            // Only the app in front may change it.
            if st.focus.as_ref().is_none_or(|f| !f.same_client_as(&d.id())) {
                return;
            }
            let old = std::mem::replace(&mut st.extras.marked, source);
            if let Some(o) = old.filter(|o| Some(o) != st.extras.marked.as_ref()) {
                o.cancelled();
            }
            st.offer_marked();
        }
    }
    fn destroyed(st: &mut State, _: ClientId, d: &ZwpPrimarySelectionDeviceV1, _: &()) {
        st.extras.marks.retain(|o| o != d);
    }
}
impl Dispatch<ZwpPrimarySelectionOfferV1, ZwpPrimarySelectionSourceV1> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &ZwpPrimarySelectionOfferV1,
        r: zwp_primary_selection_offer_v1::Request,
        src: &ZwpPrimarySelectionSourceV1,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let zwp_primary_selection_offer_v1::Request::Receive { mime_type, fd } = r
            && src.is_alive()
        {
            src.send(mime_type, fd.as_fd());
        }
    }
}

// --- dialogs, and coming to the front ---------------------------------------------

impl Dispatch<XdgWmDialogV1, ()> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &XdgWmDialogV1,
        r: xdg_wm_dialog_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        if let xdg_wm_dialog_v1::Request::GetXdgDialog { id, toplevel } = r {
            init.init(id, toplevel.data::<ObjectId>().cloned());
        }
    }
}
impl Dispatch<XdgDialogV1, Option<ObjectId>> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &XdgDialogV1,
        r: xdg_dialog_v1::Request,
        on: &Option<ObjectId>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let Some(s) = on.as_ref().and_then(|o| st.spot(o)) {
            s.modal = matches!(r, xdg_dialog_v1::Request::SetModal);
        }
    }
}
impl State {
    /// Something in sight, such as a film, wants the screen to stay on.
    pub fn keeps_awake(&self) -> bool {
        self.extras.awake.iter().any(|(_, s)| self.seen(s))
    }
}
impl Dispatch<ZwpIdleInhibitManagerV1, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &ZwpIdleInhibitManagerV1,
        r: zwp_idle_inhibit_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        if let zwp_idle_inhibit_manager_v1::Request::CreateInhibitor { id, surface } = r {
            st.extras.awake.push((init.init(id, ()), surface.id()));
        }
    }
}
impl Dispatch<ZwpIdleInhibitorV1, ()> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &ZwpIdleInhibitorV1,
        _: zwp_idle_inhibitor_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
    fn destroyed(st: &mut State, _: ClientId, i: &ZwpIdleInhibitorV1, _: &()) {
        st.extras.awake.retain(|(x, _)| x != i);
    }
}
impl Dispatch<XdgActivationV1, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &XdgActivationV1,
        r: xdg_activation_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        match r {
            xdg_activation_v1::Request::GetActivationToken { id } => drop(init.init(id, ())),
            xdg_activation_v1::Request::Activate { token, surface } => {
                let known = st.extras.tokens.iter().position(|t| *t == token);
                if let Some(i) = known {
                    st.extras.tokens.remove(i);
                    let root = st.root(&surface.id());
                    let n = st.spot(&root).map_or(0, |s| s.id);
                    if st.desktop {
                        st.raise(n);
                    }
                }
            }
            _ => {}
        }
    }
}
impl Dispatch<XdgActivationTokenV1, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        t: &XdgActivationTokenV1,
        r: xdg_activation_token_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let xdg_activation_token_v1::Request::Commit = r {
            let token = format!("pshell-{}", st.serial());
            // One that isn't in front can't bring anything there.
            if st.focus.as_ref().is_some_and(|f| f.same_client_as(&t.id())) {
                st.extras.tokens.push(token.clone());
                if st.extras.tokens.len() > 16 {
                    st.extras.tokens.remove(0);
                }
            }
            t.done(token);
        }
    }
}
