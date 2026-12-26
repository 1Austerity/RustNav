/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use cssparser::match_ignore_ascii_case;
use embedder_traits::{ClipboardAction, EditingAction, EditingMotion, InputEventResult};
use js::context::JSContext;
use script_bindings::inheritance::Castable;
use stylo_atoms::Atom;

use crate::dom::bindings::codegen::Bindings::DocumentBinding::DocumentMethods;
use crate::dom::bindings::codegen::Bindings::HTMLElementBinding::HTMLElementMethods;
use crate::dom::bindings::codegen::Bindings::NodeBinding::NodeMethods;
use crate::dom::bindings::codegen::Bindings::RangeBinding::RangeMethods;
use crate::dom::bindings::root::DomRoot;
use crate::dom::bindings::str::DOMString;
use crate::dom::comment::Comment;
use crate::dom::datatransfer::DataTransfer;
use crate::dom::document::Document;
use crate::dom::document::editing::EditingContext;
use crate::dom::event::Event;
use crate::dom::event::inputevent::{InputEvent, InputEventFlags};
use crate::dom::execcommand::basecommand::CommandName;
use crate::dom::execcommand::commands::fontsize::maybe_normalize_pixels;
use crate::dom::execcommand::history::StepKind;
use crate::dom::html::htmlelement::HTMLElement;
use crate::dom::node::Node;
use crate::dom::processinginstruction::ProcessingInstruction;
use crate::dom::selection::Selection;
use crate::dom::selection_range::RootedSelectionBoundary;
use crate::dom::staticrange::StaticRange;
use crate::dom::text_input::InputEventType;

/// <https://w3c.github.io/editing/docs/execCommand/#miscellaneous-commands>
fn is_command_listed_in_miscellaneous_section(command_name: CommandName) -> bool {
    matches!(
        command_name,
        CommandName::DefaultParagraphSeparator |
            CommandName::Redo |
            CommandName::SelectAll |
            CommandName::StyleWithCss |
            CommandName::Undo |
            CommandName::Usecss
    )
}

fn bump_selection_out_of_invalid_node(cx: &mut JSContext, selection: &Selection) -> Result<(), ()> {
    // Note: Here we make sure that if the selection range starts or ends inside of an HTML
    //       comment or PI, we get it out of there before trying to edit things. Trying to
    //       perform text editing inside of these nodes doesn't make any sense anyways and
    //       some commands aren't prepared to handle that. Picking the boundary point right
    //       before the problematic node is vaguely consistent with other browsers.
    let active_range = selection
        .active_range(cx)
        .expect("Must always have an active range");
    if let start_container = active_range.start_container() &&
        (start_container.is::<Comment>() || start_container.is::<ProcessingInstruction>())
    {
        let Some(parent) = start_container.GetParentNode() else {
            return Err(());
        };
        let _ = active_range.SetStart(cx.no_gc(), &parent, start_container.index());
    }
    if let end_container = active_range.end_container() &&
        (end_container.is::<Comment>() || end_container.is::<ProcessingInstruction>())
    {
        let Some(parent) = end_container.GetParentNode() else {
            return Err(());
        };
        let _ = active_range.SetEnd(cx.no_gc(), &parent, end_container.index());
    }
    Ok(())
}

/// <https://w3c.github.io/editing/docs/execCommand/#dfn-map-an-edit-command-to-input-type-value>
fn mapped_value_of_command(command: CommandName) -> DOMString {
    match command {
        CommandName::BackColor => "formatBackColor",
        CommandName::Bold => "formatBold",
        CommandName::CreateLink => "insertLink",
        CommandName::Cut => "deleteByCut",
        CommandName::Delete => "deleteContentBackward",
        CommandName::FontName => "formatFontName",
        CommandName::ForeColor => "formatFontColor",
        CommandName::ForwardDelete => "deleteContentForward",
        CommandName::Indent => "formatIndent",
        CommandName::InsertHorizontalRule => "insertHorizontalRule",
        CommandName::InsertLineBreak => "insertLineBreak",
        CommandName::InsertOrderedList => "insertOrderedList",
        CommandName::InsertParagraph => "insertParagraph",
        CommandName::InsertText => "insertText",
        CommandName::InsertUnorderedList => "insertUnorderedList",
        CommandName::JustifyCenter => "formatJustifyCenter",
        CommandName::JustifyFull => "formatJustifyFull",
        CommandName::JustifyLeft => "formatJustifyLeft",
        CommandName::JustifyRight => "formatJustifyRight",
        CommandName::Outdent => "formatOutdent",
        CommandName::Paste => "insertFromPaste",
        CommandName::Redo => "historyRedo",
        CommandName::Strikethrough => "formatStrikeThrough",
        CommandName::Superscript => "formatSuperscript",
        CommandName::Undo => "historyUndo",
        _ => "",
    }
    .into()
}

impl Node {
    fn is_in_plaintext_only_state(&self) -> bool {
        self.downcast::<HTMLElement>()
            .is_some_and(|el| el.ContentEditable().str() == "plaintext-only")
    }
}

impl Document {
    /// <https://w3c.github.io/editing/docs/execCommand/#enabled>
    fn selection_if_command_is_enabled(
        &self,
        cx: &mut JSContext,
        command_name: CommandName,
    ) -> Option<DomRoot<Selection>> {
        let selection = self.GetSelection(cx)?;
        // > Among commands defined in this specification, those listed in Miscellaneous commands are always enabled,
        // > except for the cut command and the paste command.
        //
        // Note: cut and paste are listed in the "clipboard commands" section, not the miscellaneous section
        if is_command_listed_in_miscellaneous_section(command_name) {
            return Some(selection);
        }
        // > The other commands defined here are enabled if the active range is not null,
        let range = selection.active_range(cx)?;
        // > its start node is either editable or an editing host,
        let start_container_editing_host = range.start_container().editing_host_of()?;
        // > the editing host of its start node is not an EditContext editing host,
        // TODO
        // > its end node is either editable or an editing host,
        let end_container_editing_host = range.end_container().editing_host_of()?;
        // > the editing host of its end node is not an EditContext editing host,
        // TODO
        // > and there is some editing host that is an inclusive ancestor of both its start node and its end node.
        // TODO

        if !command_name.is_enabled(cx, &range, &start_container_editing_host) {
            return None;
        }

        // Some commands are only enabled if the editing host is *not* in plaintext-only state.
        if !command_name.is_enabled_in_plaintext_only_state() &&
            (start_container_editing_host.is_in_plaintext_only_state() ||
                end_container_editing_host.is_in_plaintext_only_state())
        {
            None
        } else {
            Some(selection)
        }
    }

    /// <https://w3c.github.io/editing/docs/execCommand/#supported>
    fn command_if_command_is_supported(&self, command_id: &DOMString) -> Option<CommandName> {
        // https://w3c.github.io/editing/docs/execCommand/#methods-to-query-and-execute-commands
        // > All of these methods must treat their command argument ASCII case-insensitively.
        Some(match_ignore_ascii_case! { &command_id.str(),
            "backcolor" => CommandName::BackColor,
            "bold" => CommandName::Bold,
            "createlink" => CommandName::CreateLink,
            "delete" => CommandName::Delete,
            "defaultparagraphseparator" => CommandName::DefaultParagraphSeparator,
            "fontname" => CommandName::FontName,
            "fontsize" => CommandName::FontSize,
            "forecolor" => CommandName::ForeColor,
            "forwarddelete" => CommandName::ForwardDelete,
            "hilitecolor" => CommandName::HiliteColor,
            "indent" => CommandName::Indent,
            "inserthorizontalrule" => CommandName::InsertHorizontalRule,
            "insertimage" => CommandName::InsertImage,
            "insertlinebreak" => CommandName::InsertLineBreak,
            "insertparagraph" => CommandName::InsertParagraph,
            "inserttext" => CommandName::InsertText,
            "italic" => CommandName::Italic,
            "outdent" => CommandName::Outdent,
            "removeformat" => CommandName::RemoveFormat,
            "strikethrough" => CommandName::Strikethrough,
            "stylewithcss" => CommandName::StyleWithCss,
            "subscript" => CommandName::Subscript,
            "superscript" => CommandName::Superscript,
            "underline" => CommandName::Underline,
            "unlink" => CommandName::Unlink,
            // Cambio local de Oxido.
            "copy" => CommandName::Copy,
            "cut" => CommandName::Cut,
            "redo" => CommandName::Redo,
            "selectall" => CommandName::SelectAll,
            "undo" => CommandName::Undo,
            _ => return None,
        })
    }

    /// Cambio local de Oxido: las órdenes que hacen lo mismo que una tecla o que el menú: deshacer,
    /// el portapapeles y, si se está escribiendo en un campo, también escribir y borrar.
    fn command_as_editing_action(
        &self,
        cx: &mut JSContext,
        command: CommandName,
        value: &DOMString,
    ) -> Option<(EditingContext, EditingAction)> {
        let context = self
            .focus_handler()
            .focused_area()
            .element()
            .map(|element| self.editing_context(cx.no_gc(), element.upcast()))
            .unwrap_or_else(|| EditingContext::Document(DomRoot::from_ref(self)));
        let in_text_control = matches!(context, EditingContext::TextControl(..));
        let action = match command {
            CommandName::Copy => EditingAction::Clipboard(ClipboardAction::Copy),
            CommandName::Cut => EditingAction::Clipboard(ClipboardAction::Cut),
            CommandName::Redo => EditingAction::Redo,
            CommandName::SelectAll => EditingAction::SelectAll,
            CommandName::Undo => EditingAction::Undo,
            CommandName::Delete if in_text_control => {
                EditingAction::Backspace(EditingMotion::Grapheme)
            },
            CommandName::ForwardDelete if in_text_control => {
                EditingAction::Delete(EditingMotion::Grapheme)
            },
            CommandName::InsertText if in_text_control => {
                EditingAction::InsertText(value.to_string())
            },
            _ => return None,
        };
        Some((context, action))
    }

    /// Cambio local de Oxido: ejecuta una orden, con los avisos a la página y apuntando lo que cambia
    /// para poder deshacerlo.
    fn execute_command(
        &self,
        cx: &mut JSContext,
        command: CommandName,
        mut selection: DomRoot<Selection>,
        value: DOMString,
        edit: Option<UserEdit<'_>>,
    ) -> bool {
        // Step 4. If command is not in the Miscellaneous commands section:
        let affected_editing_host = if !is_command_listed_in_miscellaneous_section(command) {
            // Step 4.1. Let affected editing host be the editing host that is an inclusive ancestor
            // of the active range's start node and end node, and is not the ancestor of any editing host
            // that is an inclusive ancestor of the active range's start node and end node.
            let Some(affected_editing_host) = selection
                .active_range(cx)
                .expect("Must always have an active range")
                .CommonAncestorContainer()
                .editing_host_of()
            else {
                return false;
            };

            if edit.as_ref().is_none_or(|edit| edit.fires_beforeinput) {
                // Step 4.2. Fire an event named "beforeinput" at affected editing host using InputEvent,
                // with its bubbles and cancelable attributes initialized to true, and its data attribute initialized to null
                // Step 4.3. If the value returned by the previous step is false, return false.
                if !self.fire_input_event(
                    cx,
                    atom!("beforeinput"),
                    &affected_editing_host,
                    command,
                    edit.as_ref(),
                ) {
                    return false;
                }

                // Step 4.4. If command is not enabled, return false.
                let Some(new_selection) = self.selection_if_command_is_enabled(cx, command) else {
                    return false;
                };
                selection = new_selection;
            }

            // Step 4.5. Let affected editing host be the editing host that is an inclusive ancestor
            // of the active range's start node and end node, and is not the ancestor of any editing host
            // that is an inclusive ancestor of the active range's start node and end node.
            selection
                .active_range(cx)
                .expect("Must always have an active range")
                .CommonAncestorContainer()
                .editing_host_of()
        } else {
            None
        };

        if affected_editing_host.is_some() &&
            bump_selection_out_of_invalid_node(cx, &selection).is_err()
        {
            return false;
        }

        let kind = match command {
            CommandName::InsertText => StepKind::Typing {
                ends_word: value.str().ends_with(char::is_whitespace),
            },
            CommandName::Delete if selection.collapsed() => StepKind::DeletingBackward,
            CommandName::ForwardDelete if selection.collapsed() => StepKind::DeletingForward,
            _ => StepKind::Other,
        };
        let is_recording = affected_editing_host.is_some() &&
            self.editing_history().start_recording(&selection);
        if let Some((start, end)) = edit.as_ref().and_then(|edit| edit.selects.as_ref()) &&
            start.container.is_connected() &&
            end.container.is_connected() &&
            start.offset <= start.container.len() &&
            end.offset <= end.container.len()
        {
            selection.set_anchor_and_focus(cx, start, end);
        }

        // Step 5. Take the action for command, passing value to the instructions as an argument.
        let result = command.execute(cx, self, &selection, value);
        if is_recording && let Some(host) = affected_editing_host.as_ref() {
            self.editing_history()
                .finish_recording(host, &selection, kind);
        }
        // Step 6. If the previous step returned false, return false.
        if !result {
            return false;
        }
        // Step 7. If the action modified DOM tree, then fire an event named "input" at affected editing
        // host using InputEvent, with its isTrusted and bubbles attributes initialized to true,
        // inputType attribute initialized to the mapped value of command, and its data attribute initialized to null.
        if let Some(affected_editing_host) = affected_editing_host {
            self.fire_input_event(
                cx,
                atom!("input"),
                &affected_editing_host,
                command,
                edit.as_ref(),
            );
        }

        // Step 8. Return true.
        true
    }

    /// Cambio local de Oxido: avisa de una edición en una zona editable, antes (`beforeinput`) o
    /// después (`input`) de hacerla. Devuelve `false` si la página la cancela.
    pub(crate) fn fire_input_event(
        &self,
        cx: &mut JSContext,
        event_type: Atom,
        editing_host: &Node,
        command: CommandName,
        edit: Option<&UserEdit<'_>>,
    ) -> bool {
        let is_before = event_type == atom!("beforeinput");
        let mut flags = InputEventFlags::BUBBLES;
        if is_before && edit.is_none_or(|edit| edit.input_type.is_beforeinput_cancelable()) {
            flags |= InputEventFlags::CANCELABLE;
        }
        if edit.is_some_and(|edit| edit.input_type.is_composing()) {
            flags |= InputEventFlags::COMPOSING;
        }
        let window = self.window();
        let event = InputEvent::new(
            cx,
            window,
            None,
            event_type,
            flags,
            Some(window),
            0,
            edit.and_then(|edit| edit.data.clone()),
            edit.map_or_else(
                || mapped_value_of_command(command),
                |edit| DOMString::from(edit.input_type.as_str()),
            ),
        );
        if let Some(edit) = edit {
            let target_range = is_before
                .then_some(edit.target.as_ref())
                .flatten()
                .map(|(start, end)| {
                    StaticRange::new(
                        cx,
                        self,
                        &start.container,
                        start.offset,
                        &end.container,
                        end.offset,
                    )
                });
            event.set_editing_details(edit.data_transfer, target_range.as_deref());
        }
        let event = event.upcast::<Event>();
        if edit.is_some() || !is_before {
            event.set_trusted(true);
        }
        event.fire(cx, editing_host.upcast())
    }

    /// Cambio local de Oxido: hace una edición que pide el usuario con el teclado, el menú o el
    /// portapapeles.
    pub(crate) fn execute_user_edit(
        &self,
        cx: &mut JSContext,
        command: CommandName,
        value: DOMString,
        edit: UserEdit<'_>,
    ) -> bool {
        let Some(selection) = self.selection_if_command_is_enabled(cx, command) else {
            return false;
        };
        self.execute_command(cx, command, selection, value, Some(edit))
    }
}

/// Cambio local de Oxido: lo que se le cuenta a la página de una edición del usuario.
pub(crate) struct UserEdit<'a> {
    pub(crate) input_type: InputEventType,
    pub(crate) data: Option<DOMString>,
    pub(crate) data_transfer: Option<&'a DataTransfer>,
    /// La parte del documento que va a cambiar.
    pub(crate) target: Option<(RootedSelectionBoundary, RootedSelectionBoundary)>,
    /// Lo que hay que elegir antes de ejecutar la orden, si no es lo que ya está elegido.
    pub(crate) selects: Option<(RootedSelectionBoundary, RootedSelectionBoundary)>,
    pub(crate) fires_beforeinput: bool,
}

impl UserEdit<'_> {
    pub(crate) fn new(input_type: InputEventType, data: Option<DOMString>) -> Self {
        Self {
            input_type,
            data,
            data_transfer: None,
            target: None,
            selects: None,
            fires_beforeinput: true,
        }
    }
}

pub(crate) trait DocumentExecCommandSupport {
    fn is_command_supported(&self, command_id: DOMString) -> bool;
    fn is_command_indeterminate(&self, cx: &mut JSContext, command_id: DOMString) -> bool;
    fn command_state_for_command(&self, cx: &mut JSContext, command_id: DOMString) -> bool;
    fn command_value_for_command(&self, cx: &mut JSContext, command_id: DOMString) -> DOMString;
    fn check_support_and_enabled(
        &self,
        cx: &mut JSContext,
        command_id: &DOMString,
    ) -> Option<(CommandName, DomRoot<Selection>)>;
    fn exec_command_for_command_id(
        &self,
        cx: &mut JSContext,
        command_id: DOMString,
        value: DOMString,
    ) -> bool;
}

impl DocumentExecCommandSupport for Document {
    /// <https://w3c.github.io/editing/docs/execCommand/#querycommandsupported()>
    fn is_command_supported(&self, command_id: DOMString) -> bool {
        self.command_if_command_is_supported(&command_id).is_some()
    }

    /// <https://w3c.github.io/editing/docs/execCommand/#querycommandindeterm()>
    fn is_command_indeterminate(&self, cx: &mut JSContext, command_id: DOMString) -> bool {
        // Step 1. If command is not supported or has no indeterminacy, return false.
        // Step 2. Return true if command is indeterminate, otherwise false.
        self.command_if_command_is_supported(&command_id)
            .is_some_and(|command| command.is_indeterminate(cx, self))
    }

    /// <https://w3c.github.io/editing/docs/execCommand/#querycommandstate()>
    fn command_state_for_command(&self, cx: &mut JSContext, command_id: DOMString) -> bool {
        // Step 1. If command is not supported or has no state, return false.
        let Some(command) = self.command_if_command_is_supported(&command_id) else {
            return false;
        };
        let Some(state) = command.current_state(cx, self) else {
            return false;
        };
        // Step 2. If the state override for command is set, return it.
        // Step 3. Return true if command's state is true, otherwise false.
        self.state_override(&command).unwrap_or(state)
    }

    /// <https://w3c.github.io/editing/docs/execCommand/#querycommandvalue()>
    fn command_value_for_command(&self, cx: &mut JSContext, command_id: DOMString) -> DOMString {
        // Step 1. If command is not supported or has no value, return the empty string.
        let Some(command) = self.command_if_command_is_supported(&command_id) else {
            return DOMString::new();
        };
        let Some(value) = command.current_value(cx, self) else {
            return DOMString::new();
        };
        // Step 3. If the value override for command is set, return it.
        self.value_override(&command)
            .map(|value_override| {
                // Step 2. If command is "fontSize" and its value override is set,
                // convert the value override to an integer number of pixels and return the legacy font size for the result.
                if command == CommandName::FontSize {
                    maybe_normalize_pixels(&value_override, self).unwrap_or(value_override)
                } else {
                    value_override
                }
            })
            // Step 4. Return command's value.
            .unwrap_or(value)
    }

    /// <https://w3c.github.io/editing/docs/execCommand/#querycommandenabled()>
    fn check_support_and_enabled(
        &self,
        cx: &mut JSContext,
        command_id: &DOMString,
    ) -> Option<(CommandName, DomRoot<Selection>)> {
        // Step 2. Return true if command is both supported and enabled, false otherwise.
        let command = self.command_if_command_is_supported(command_id)?;
        // Cambio local de Oxido.
        if let Some((context, action)) =
            self.command_as_editing_action(cx, command, &DOMString::new())
        {
            let enabled = match action {
                EditingAction::Clipboard(ClipboardAction::Cut) => {
                    context.has_uncollapsed_selection() && context.cutting_enabled()
                },
                EditingAction::Clipboard(_) => {
                    context.has_uncollapsed_selection() && context.copying_enabled()
                },
                EditingAction::Redo => context.can_redo(),
                EditingAction::Undo => context.can_undo(),
                EditingAction::SelectAll => context.has_selectable_text(),
                _ => context.pasting_enabled(),
            };
            return enabled
                .then(|| self.GetSelection(cx))
                .flatten()
                .map(|selection| (command, selection));
        }
        let selection = self.selection_if_command_is_enabled(cx, command)?;
        Some((command, selection))
    }

    /// <https://w3c.github.io/editing/docs/execCommand/#execcommand()>
    fn exec_command_for_command_id(
        &self,
        cx: &mut JSContext,
        command_id: DOMString,
        value: DOMString,
    ) -> bool {
        // Cambio local de Oxido.
        if let Some(command) = self.command_if_command_is_supported(&command_id) &&
            let Some((context, action)) = self.command_as_editing_action(cx, command, &value)
        {
            if let EditingAction::Clipboard(clipboard_action) = action {
                // Una página solo puede escribir en el portapapeles si el usuario acaba de hacer algo.
                if !self.window().has_transient_activation() {
                    return false;
                }
                let has_selection = context.has_uncollapsed_selection();
                let result = self.handle_clipboard_action(cx, &context, clipboard_action);
                return result.contains(InputEventResult::DefaultPrevented) ||
                    (has_selection && result.contains(InputEventResult::Consumed));
            }
            return context.perform_editing_action(cx, action);
        }

        // Step 3. If command is not supported or not enabled, return false.
        let Some((command, selection)) = self.check_support_and_enabled(cx, &command_id) else {
            return false;
        };
        self.execute_command(cx, command, selection, value, None)
    }
}
