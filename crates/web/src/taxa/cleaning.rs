use libpropagation::{
    auth::PermissionCode, citation::CleaningProcedureCitation, cleaning::CleaningProcedure,
};
use serde::Deserialize;
use topcoat::{
    context::{Cx, memoize},
    icon::icon,
    metadata::Metadata,
    router::{
        content::Form,
        error::{RouterErrorExt, SeeOther, see_other},
        href, page, path_param, route,
    },
    runtime::{Event, Signal, shard, signal},
    view::{Attributes, View, attributes, component, element_id, view},
};
use tracing::trace;

use crate::{
    Subtitle,
    actions::{Action, ActionItemType},
    assets::mdi,
    components::{
        action_menu::*,
        breadcrumb::*,
        button::*,
        card::*,
        citations::citation_list,
        cited_object::*,
        dialog::*,
        field::*,
        input::*,
        pn::{item_term, item_value},
        textarea::*,
    },
    context::{db, require_user_with_permission},
    flash::{self, FlashMessage},
    taxa,
};

path_param!(pub cleaning_id: u64 else bad_request);
path_param!(pub citation_id: u64 else bad_request);

#[memoize(as_ref)]
async fn cleaning_procedure(cx: &Cx) -> topcoat::Result<CleaningProcedure> {
    let taxon_id = *taxa::taxon_id(cx)?;
    let cleaning_id = *cleaning_id(cx)?;
    Ok(CleaningProcedure::filter(
        CleaningProcedure::fields()
            .taxon_id()
            .eq(taxon_id)
            .and(CleaningProcedure::fields().id().eq(cleaning_id)),
    )
    .include(CleaningProcedure::fields().taxon())
    .include(CleaningProcedure::fields().citation_links().citation())
    .one()
    .exec(&mut db(cx))
    .await
    .ok_or_not_found()?)
}

#[page(
    "/taxa/{taxon_id}/cleaning/{cleaning_id}",
    with(Metadata::from_fn(
        async |cx| {
            let proc = cleaning_procedure(cx).await?;
            Ok(
                Metadata::new().subtitle(
                    format!(
                        "Seed processing procedure {} for {}",
                        proc.id,
                        proc.taxon.get().complete_name,
                    ),
                ),
            )
        },
    ))
)]
pub async fn details(cx: &Cx) -> topcoat::Result<impl View> {
    let delete_dialog_open = signal(cx, || false);

    let proc = cleaning_procedure(cx).await?;
    trace!(?proc);
    let actions = [
        Action {
            name: "Edit".to_string(),
            permission: Some(PermissionCode::TaxonCleaningEdit),
            attrs: attributes! {
                href=(href!(modify, taxa::taxon_id: proc.taxon_id, cleaning_id: proc.id))
            },
            item_type: ActionItemType::Link,
        },
        Action {
            name: "Delete".to_string(),
            permission: Some(PermissionCode::TaxonCleaningDelete),
            attrs: attributes! {
                @click=$(|_e: topcoat::runtime::Event| {
                    delete_dialog_open.set(true);
                })
                class="text-destructive"
            },
            item_type: ActionItemType::Button,
        },
    ];

    Ok(view! {
        let taxon = proc.taxon.get();
        <div class="flex flex-col gap-4">
            <hgroup>
                breadcrumb(
                    breadcrumb_list(
                        breadcrumb_item(
                            breadcrumb_link(
                                attrs: attributes! { href=(href!(taxa::details, taxa::taxon_id: taxon.id)) },
                                (&taxon.complete_name)
                            )
                        )
                        breadcrumb_separator()
                        breadcrumb_item(breadcrumb_page(("Seed Processing")))
                        breadcrumb_separator()
                        breadcrumb_item(breadcrumb_page((proc.id.to_string())))
                    )
                )
                <div class="flex items-baseline">
                    <div>
                        <h1 class="mb-0"><span>(&proc.name)</span></h1>
                        <div class="text-muted-foreground">
                            "A seed processing procedure for "
                            <span class="latin text-foreground">
                                (&taxon.complete_name)
                            </span>
                        </div>
                    </div>
                    <div class="ms-auto">action_menu(actions: actions.as_slice())</div>
                </div>
            </hgroup>
            card(
                card_content(
                    <div class="flex flex-col gap-6">
                        <section>
                            <h3>"Instructions"</h3>
                            <div class="text-lg leading-7">(&proc.instructions)</div>
                        </section>
                        <section>
                            <h3>"Additional Notes"</h3>
                            <div>
                                if let Some(notes) = proc.notes.as_ref() {
                                    (notes)
                                } else {
                                    <span class="text-muted-foregound text-sm">
                                        "No notes for this procedure"
                                    </span>
                                }
                            </div>
                        </section>
                        <section>
                            <h3>"Citations"</h3>
                            let citations = proc
                                .citation_links
                                .get()
                                .iter()
                                .map(|cl| cl.citation.get())
                                .collect::<Vec<_>>();
                            <div>
                                if citations.is_empty() {
                                    <span class="text-muted-foregound text-sm">
                                        "No citations for this procedure"
                                    </span>
                                } else {
                                    citation_list(citations: citations)
                                }
                            </div>
                        </section>
                    </div>
                )
            )
        </div>
    })
}

#[component]
async fn cleaning_procedure_form(
    cx: &Cx,
    #[default] attrs: Attributes,
    procedure: Option<&CleaningProcedure>,
) -> topcoat::Result<impl View> {
    Ok(view! {
        <form (attrs)>
            field_set(
                field(
                    field_label("Name")
                    input(
                        attrs: attributes! { name="name" value=(procedure.map(|p| &p.name)) }
                    )
                )
                field(
                    field_label("Instructions")
                    textarea(
                        attrs: attributes! { rows="8" name="instructions" },
                        (procedure.map(|p| &p.instructions))
                    )
                )
                field(
                    field_label("Additional Notes")
                    textarea(
                        attrs: attributes! { rows="5" name="notes" },
                        (procedure.map(|p| p.notes.as_deref().unwrap_or_default()))
                    )
                )
            )
        </form>
    })
}

#[page(
    "/taxa/{taxon_id}/cleaning/{cleaning_id}/edit",
    with(Metadata::from_fn(
        async |cx| {
            let proc = cleaning_procedure(cx).await?;
            Ok(
                Metadata::new().subtitle(
                    format!(
                        "Edit seed processing procedure {} for {}",
                        proc.id,
                        proc.taxon.get().complete_name,
                    ),
                ),
            )
        },
    ))
)]
pub async fn modify(cx: &Cx) -> topcoat::Result<impl View> {
    let _ = require_user_with_permission(cx, PermissionCode::TaxonCleaningEdit).await?;
    let cleaning_procedure = cleaning_procedure(cx).await?;

    let delete_citation_data = signal(cx, || None::<(u64, String)>);
    let add_citation_dialog_open = signal(cx, || false);

    Ok(view! {
        let taxon = cleaning_procedure.taxon.get();
        <section>
            <hgroup>
                breadcrumb(
                    breadcrumb_list(
                        breadcrumb_item(
                            breadcrumb_link(
                                attrs: attributes! { href=(href!(taxa::details, taxa::taxon_id: taxon.id)) },
                                (&taxon.complete_name)
                            )
                        )
                        breadcrumb_separator()
                        breadcrumb_item(breadcrumb_page("Seed Processing"))
                        breadcrumb_separator()
                        breadcrumb_item(
                            breadcrumb_link(
                                attrs: attributes! {
                                    href=(href!(
                                        details,
                                        taxa::taxon_id: taxon.id,
                                        cleaning_id: cleaning_procedure.id,
                                    ))
                                },
                                (cleaning_procedure.id)
                            )
                        )
                        breadcrumb_separator()
                        breadcrumb_item(breadcrumb_page("Edit"))
                    )
                )
                <h1>"Edit Seed Processing Procedure"</h1>
            </hgroup>
        </section>
        cited_object_layout(
            cited_object_main_content(
                card_header(card_title("Procedure Details"))
                card_content(
                    cleaning_procedure_form(procedure: Some(cleaning_procedure))
                )
            )
            cited_object_citation_section(
                for citation_link in cleaning_procedure.citation_links.get() {
                    let citation = citation_link.citation.get();
                    cited_object_citation_item(
                        let citation_data = (citation.id, citation.format_cse());
                        <span class="text-muted-foreground">
                            (citation.id)
                            "."
                        </span>
                        <span class="text-wrap">(citation.format_cse())</span>
                        button(
                            size: ButtonSize::Sm,
                            variant: ButtonVariant::Destructive,
                            attrs: attributes! {
                                @click=$(|e: Event| {
                                    e.prevent_default();
                                    delete_citation_data.set(Some(citation_data));
                                })
                            },
                            icon(data: mdi::REMOVE)
                        )
                    )
                }
                cited_object_citation_item(
                    button(
                        size: ButtonSize::Sm,
                        variant: ButtonVariant::Outline,
                        attrs: attributes! {
                            @click=$(|e: Event| {
                                e.prevent_default();
                                add_citation_dialog_open.set(true);
                            })
                        },
                        icon(data: mdi::ADD)
                    )
                    <span>"Add citation"</span>
                )
            )
        )
        let citation_ids = cleaning_procedure
            .citation_links
            .get()
            .iter()
            .map(|link| link.citation_id)
            .collect::<Vec<_>>();
        add_citation_dialog(
            title: "Add a new citation to this cleaning procedure",
            open_sig: add_citation_dialog_open.clone(),
            exclude: citation_ids,
            form_attrs: attributes! {
                method="POST"
                action=(href!(
                    add_citation,
                    taxa::taxon_id: taxon.id,
                    cleaning_id: cleaning_procedure.id,
                ))
            }
        )
        remove_citation_dialog(
            remove_signal: delete_citation_data.clone(),
            form_attrs: attributes! {
                action=(delete_citation_data
                    .get()
                    .map(
                        |d| Some(
                                href!(
                                    remove_citation,
                                    taxa::taxon_id: taxon.id,
                                    cleaning_id: cleaning_procedure.id,
                                    citation_id: d.0,
                                ),
                            ),
                    ))
                method="POST"
            },
            remove_citation_dialog_context(
                remove_citation_dialog_context_item(
                    item_term("Taxon")
                    item_value(
                        attrs: attributes! { class="latin" },
                        (&taxon.complete_name)
                    )
                )
                remove_citation_dialog_context_item(
                    item_term("Seed Processing Procedure")
                    item_value(
                        (format!(
                            "{}: {}",
                            cleaning_procedure.id,
                            cleaning_procedure.name,
                        ))
                    )
                )
            )
        )
    })
}

#[derive(Debug, Deserialize)]
struct AddCitationParams {
    citation_id: u64,
}

#[route(POST "/taxa/{taxon_id}/cleaning/{cleaning_id}/citations")]
pub async fn add_citation(
    cx: &Cx,
    Form(params): Form<AddCitationParams>,
) -> topcoat::Result<SeeOther> {
    let _ = require_user_with_permission(cx, PermissionCode::TaxonCleaningEdit).await?;

    let taxon_id = *taxa::taxon_id(cx)?;
    let cleaning_id = *cleaning_id(cx)?;
    CleaningProcedureCitation::create()
        .cleaning_id(cleaning_id)
        .citation_id(params.citation_id)
        .exec(&mut db(cx))
        .await?;
    Ok(see_other(
        href!(modify, taxa::taxon_id: taxon_id, cleaning_id: cleaning_id).resolve(cx),
    ))
}

#[route(POST "/taxa/{taxon_id}/cleaning/{cleaning_id}/delete")]
pub async fn delete(cx: &Cx) -> topcoat::Result<SeeOther> {
    let _ = require_user_with_permission(cx, PermissionCode::TaxonCleaningDelete).await?;
    let mut db = db(cx);
    let taxon_id = *taxa::taxon_id(cx)?;
    let cleaning_id = *cleaning_id(cx)?;
    _ = CleaningProcedure::filter(
        CleaningProcedure::fields()
            .taxon_id()
            .eq(taxon_id)
            .and(CleaningProcedure::fields().id().eq(cleaning_id)),
    )
    .one()
    .exec(&mut db)
    .await
    .ok_or_not_found()?;
    CleaningProcedure::delete_by_id(&mut db, cleaning_id).await?;
    Ok(see_other(
        href!(taxa::details, taxa::taxon_id: taxon_id).resolve(cx),
    ))
}

/// Content for the dialog confirming deletion of a cleaning procedure.
///
/// Renders nothing while `cleaning_id` is `None` (dialog closed). When set, the
/// shard re-renders with details of the procedure and a form that POSTs to
/// [`delete`]. The shard has its own endpoint, so it checks permissions itself.
#[shard]
pub async fn delete_confirmation(
    cx: &Cx,
    cleaning_id: Option<u64>,
    delete_signal: Signal<Option<u64>>,
) -> topcoat::Result<impl View> {
    let procedure = match cleaning_id {
        Some(id) => {
            require_user_with_permission(cx, PermissionCode::TaxonCleaningDelete).await?;
            Some(
                CleaningProcedure::filter_by_id(id)
                    .include(CleaningProcedure::fields().taxon())
                    .one()
                    .exec(&mut db(cx))
                    .await
                    .ok_or_not_found()?,
            )
        }
        None => None,
    };

    Ok(view! {
        if let Some(procedure) = procedure {
            let taxon = procedure.taxon.get();
            <section class="flex flex-col gap-3">
                <div>
                    item_term("Taxon")
                    item_value(
                        attrs: attributes! { class="latin" },
                        (&taxon.complete_name)
                    )
                </div>
                <div>
                    item_term("Cleaning Procedure")
                    item_value((format!("{}: {}", procedure.id, procedure.name)))
                </div>
            </section>
            dialog_footer(
                button(
                    variant: ButtonVariant::Secondary,
                    attrs: attributes! {
                        @click=$(|e: Event| {
                            e.prevent_default();
                            delete_signal.set(None)
                        })
                    },
                    "Cancel"
                )
                <form
                    method="POST"
                    action=(href!(
                        delete,
                        taxa::taxon_id: procedure.taxon_id,
                        cleaning_id: procedure.id,
                    ))
                    @submit=$(|_e: Event| delete_signal.set(None))
                >
                    button(variant: ButtonVariant::Destructive, "Delete")
                </form>
            )
        }
    })
}

#[route(POST "/taxa/{taxon_id}/cleaning/{cleaning_id}/citations/{citation_id}/delete")]
pub async fn remove_citation(cx: &Cx) -> topcoat::Result<SeeOther> {
    let _ = require_user_with_permission(cx, PermissionCode::TaxonCleaningEdit).await?;
    let taxon_id = *taxa::taxon_id(cx)?;
    let cleaning_id = *cleaning_id(cx)?;
    let citation_id = *citation_id(cx)?;
    CleaningProcedureCitation::delete_by_citation_id_and_cleaning_id(
        &mut db(cx),
        citation_id,
        cleaning_id,
    )
    .await?;
    Ok(see_other(
        href!(modify, taxa::taxon_id: taxon_id, cleaning_id: cleaning_id).resolve(cx),
    ))
}

#[derive(Debug, Deserialize)]
struct AddCleaningParams {
    name: String,
    instructions: String,
    notes: Option<String>,
}

#[route(POST "/taxa/{taxon_id}/cleaning/new")]
pub async fn add_cleaning_procedure(
    cx: &Cx,
    Form(params): Form<AddCleaningParams>,
) -> topcoat::Result<SeeOther> {
    let _ = require_user_with_permission(cx, PermissionCode::TaxonCleaningCreate).await?;

    let taxon_id = *taxa::taxon_id(cx)?;
    flash::push_message(
        cx,
        match CleaningProcedure::create()
            .taxon_id(taxon_id)
            .name(params.name)
            .instructions(params.instructions)
            .notes(params.notes)
            .exec(&mut db(cx))
            .await
        {
            Ok(proc) => FlashMessage::Success(format!(
                "Added seed processing procedure {} to taxon {}",
                proc.id, taxon_id
            )),
            Err(e) => {
                tracing::warn!("failed to add seed processing procedure to taxon {taxon_id}: {e}",);
                FlashMessage::Failure(
                    "Failed to add seed processing procedure to this taxon".to_string(),
                )
            }
        },
    )?;
    Ok(see_other(
        href!(taxa::details, taxa::taxon_id: taxon_id).resolve(cx),
    ))
}

#[component]
pub async fn add_cleaning_procedure_dialog(
    cx: &Cx,
    open_sig: Signal<bool>,
    #[default] form_attrs: Attributes,
) -> topcoat::Result<impl View> {
    let form_id = element_id(cx);
    Ok(view! {
        dialog(
            open: $(open_sig.get()),
            dialog_content(
                dialog_header(
                    dialog_title("Add a new seed processing procedure to this taxon")
                )
                cleaning_procedure_form(
                    attrs: attributes! { id=(&form_id) (form_attrs) },
                    procedure: None
                )
                dialog_footer(
                    button(
                        variant: ButtonVariant::Secondary,
                        attrs: attributes! {
                            @click=$(|e: topcoat::runtime::Event| {
                                e.prevent_default();
                                open_sig.set(false)
                            })
                        },
                        "Cancel"
                    )
                    button(
                        variant: ButtonVariant::Primary,
                        attrs: attributes! { form=(&form_id) },
                        "Add"
                    )
                )
            )
        )
    })
}
