use libpropagation::{
    auth::PermissionCode,
    citation::PropagationProcedureCitation,
    propagation::{ProcedureType, PropagationProcedure},
    taxonomy::{Taxon, TaxonPropagationProcedure},
};
use serde::Deserialize;
use strum::IntoEnumIterator;
use topcoat::{
    context::{Cx, memoize, try_context},
    icon::icon,
    metadata::Metadata,
    router::{
        Body, Method, Slot, StatusCode,
        content::Form,
        error::{RouterErrorExt, SeeOther, rewrite, see_other},
        href, layout, page, path_param, route,
    },
    runtime::{Event, signal},
    view::{Attributes, Child, View, attributes, class, component, view},
};
use tracing::trace;

use crate::{
    Subtitle,
    actions::{Action, ActionItemType},
    assets::mdi,
    components::{
        action_menu::action_menu,
        alert_dialog::alert_dialog,
        badge::{BadgeVariant, badge},
        button::*,
        card::*,
        citations::citation_list,
        cited_object::*,
        dialog::*,
        field::*,
        input::*,
        pn::{item_term, item_value},
        select::*,
        textarea::*,
    },
    context::{db, require_user_with_permission},
    crumb::{Crumb, crumbs},
    flash::{self, FlashMessage, push_message},
    taxa,
};

path_param!(pub propagation_id: u64 else bad_request);
path_param!(pub citation_id: u64 else bad_request);

#[layout(
    "/admin/propagation",
    with(Crumb::new(
        async |cx| Ok(
                ("Propagation Procedures".to_string(), Some(href!(list).resolve(cx))),
            ),
    ))
)]
pub async fn propagation_admin_shell(cx: &Cx, slot: Slot<'_>) -> topcoat::Result<impl View> {
    Ok(view! { (slot) })
}

#[page("/admin/propagation", with(Metadata::new().subtitle("Propagation Procedures")))]
pub async fn list(cx: &Cx) -> topcoat::Result<impl View> {
    let _user = require_user_with_permission(cx, PermissionCode::PropagationEdit).await?;
    let mut db = db(cx);
    let procedures = PropagationProcedure::all().exec(&mut db).await?;
    trace!(?procedures);
    Ok(view! {
        crumbs()
        <h1>"Propagation Procedures"</h1>
        <ul>
            for p in procedures {
                <li class="flex items-baseline gap-2">
                    <span>
                        <a href=(href!(details, propagation_id: p.id))>(p.id)</a>
                    </span>
                    <span>
                        <span>(&p.name)</span>
                        <span class="inline-block mx-2">
                            <a
                                class=(button_variants(
                                    ButtonVariant::Secondary,
                                    ButtonSize::default(),
                                ))
                                href=(href!(modify, propagation_id: p.id))
                            >
                                icon(data: mdi::EDIT)
                            </a>
                        </span>
                    </span>
                </li>
            }
            <li>
                <a
                    href=(href!(new))
                    class=(button_variants(ButtonVariant::Primary, ButtonSize::Md))
                >
                    "New Propagation Procedure"
                </a>
            </li>
        </ul>
    })
}

#[derive(Deserialize, Debug, Clone)]
struct PropagationProcedureParams {
    #[serde(rename = "procedure_name")]
    name: String,
    #[serde(rename = "procedure_type")]
    r#type: ProcedureType,
    #[serde(rename = "procedure_instructions")]
    instructions: String,
    #[serde(rename = "procedure_notes")]
    notes: Option<String>,
}

impl From<&PropagationProcedure> for PropagationProcedureParams {
    fn from(value: &PropagationProcedure) -> Self {
        Self {
            name: value.name.clone(),
            r#type: value.r#type,
            instructions: value.instructions.clone(),
            notes: value.notes.clone(),
        }
    }
}

impl PropagationProcedureParams {
    fn validate(&self) -> Option<PropagationProcedureParamErrors> {
        let mut errors = PropagationProcedureParamErrors::default();

        if self.name.trim().is_empty() {
            errors.name = Some("Procedure name is required".to_string());
        }
        if self.instructions.trim().is_empty() {
            errors.instructions = Some("Instructions are required".to_string());
        }

        if errors.is_empty() {
            None
        } else {
            Some(errors)
        }
    }
}

#[derive(Deserialize, Debug, Default, Clone)]
struct PropagationProcedureParamErrors {
    pub name: Option<String>,
    pub r#type: Option<String>,
    pub instructions: Option<String>,
    pub notes: Option<String>,
}

impl PropagationProcedureParamErrors {
    fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.r#type.is_none()
            && self.instructions.is_none()
            && self.notes.is_none()
    }
}

struct PropagationProcedureRejected {
    form: PropagationProcedureParams,
    errors: PropagationProcedureParamErrors,
}

#[route(POST "/admin/propagation/{propagation_id}")]
pub async fn do_modify(
    cx: &Cx,
    Form(params): Form<PropagationProcedureParams>,
) -> topcoat::Result<SeeOther> {
    let _user = require_user_with_permission(cx, PermissionCode::PropagationEdit).await?;
    let id = *propagation_id(cx)?;

    if let Some(errors) = params.validate() {
        return Err(
            rewrite(href!(modify, propagation_id: id).resolve(cx), Body::empty())
                .method(Method::GET)
                .with(PropagationProcedureRejected {
                    form: params,
                    errors,
                })
                .into(),
        );
    }

    PropagationProcedure::update_by_id(id)
        .name(params.name)
        .r#type(params.r#type)
        .instructions(params.instructions)
        .notes(params.notes)
        .exec(&mut db(cx))
        .await?;
    push_message(
        cx,
        FlashMessage::Success(format!("Updated propagation procedure {id}")),
    )?;

    Ok(see_other(href!(details, propagation_id: id).resolve(cx)))
}

#[route(POST "/admin/propagation/new")]
pub async fn do_create(
    cx: &Cx,
    Form(params): Form<PropagationProcedureParams>,
) -> topcoat::Result<SeeOther> {
    let _user = require_user_with_permission(cx, PermissionCode::PropagationCreate).await?;

    if let Some(errors) = params.validate() {
        return Err(rewrite(href!(new).resolve(cx), Body::empty())
            .method(Method::GET)
            .with(PropagationProcedureRejected {
                form: params,
                errors,
            })
            .into());
    }

    let proc = PropagationProcedure::create()
        .name(params.name)
        .r#type(params.r#type)
        .instructions(params.instructions)
        .notes(params.notes)
        .exec(&mut db(cx))
        .await?;
    push_message(
        cx,
        FlashMessage::Success(format!("Created new propagation procedure {}", proc.id)),
    )?;

    Ok(see_other(
        href!(details, propagation_id: proc.id).resolve(cx),
    ))
}

#[component]
async fn propagation_procedure_form(
    cx: &Cx,
    procedure: Option<&PropagationProcedure>,
    #[default] mut attrs: Attributes,
    #[default] child: Child<'_>,
) -> topcoat::Result<impl View> {
    let rejected = try_context::<PropagationProcedureRejected>(cx);
    let errors = rejected.map(|r| &r.errors);
    let params = rejected
        .map(|r| r.form.clone())
        .or_else(|| procedure.map(PropagationProcedureParams::from));

    Ok(view! {
        if rejected.is_some() {
            (StatusCode::UNPROCESSABLE_ENTITY)
        }
        <form class=(class!("flex flex-col gap-6", attrs.remove("class"))) (attrs)>
            field_set(
                field(
                    field_label("Procedure Name")
                    field_description("A short name for this propagation procedure.")
                    input(
                        attrs: attributes! {
                            name="procedure_name"
                            type="text"
                            value=(params.as_ref().map(|p| &p.name))
                        }
                    )
                    if let Some(msg) = errors.and_then(|e| e.name.as_ref()) {
                        field_error((msg))
                    }
                )
                field(
                    field_label("Procedure type")
                    field_description(
                        "The stage of propagation that these instructions apply to."
                    )
                    select(
                        attrs: attributes! { name="procedure_type" },
                        for t in ProcedureType::iter() {
                            <option
                                value=(serde_plain::to_string(&t)?)
                                if params.as_ref().is_some_and(|p| p.r#type == t) {
                                    selected=(true)
                                }
                            >
                                (t.to_string())
                            </option>
                        }
                    )
                    if let Some(msg) = errors.and_then(|e| e.r#type.as_ref()) {
                        field_error((msg))
                    }
                )
                field(
                    field_label("Instructions")
                    field_description(
                        "Shared guidance that applies to every taxon using this procedure."
                    )
                    textarea(
                        attrs: attributes! { name="procedure_instructions" rows="8" },
                        (params.as_ref().map(|p| &p.instructions))
                    )
                    if let Some(msg) = errors.and_then(|e| e.instructions.as_ref()) {
                        field_error((msg))
                    }
                )
                field(
                    field_label("Additional Notes")
                    field_description(
                        "Optional context, caveats, or other notes about this procedure."
                    )
                    textarea(
                        attrs: attributes! { name="procedure_notes" rows="5" },
                        (params.as_ref().and_then(|p| p.notes.as_ref()))
                    )
                    if let Some(msg) = errors.and_then(|e| e.notes.as_ref()) {
                        field_error((msg))
                    }
                )
            )
            (child)
        </form>
    })
}

#[page(
    "/admin/propagation/{propagation_id}",
    with(Metadata::from_fn(
        async |cx| {
            let procedure = propagation_procedure(cx).await?;
            Ok(Metadata::new().subtitle(format!("Edit {}", procedure.name)))
        },
    )),
    with(Crumb::new(async |cx| Ok((propagation_id(cx)?.to_string(), None))))
)]
pub async fn modify(cx: &Cx) -> topcoat::Result<impl View> {
    let _user = require_user_with_permission(cx, PermissionCode::PropagationEdit).await?;
    let procedure = propagation_procedure(cx).await?;

    let delete_citation_data = signal(cx, || None::<(u64, String)>);
    let add_citation_dialog_open = signal(cx, || false);

    Ok(view! {
        <div class="flex flex-col gap-6">
            <section>
                <hgroup>
                    crumbs()
                    <div class="flex flex-wrap items-center gap-3">
                        <h1 class="mb-0">"Edit a Propagation Procedure"</h1>
                        badge(
                            variant: BadgeVariant::Secondary,
                            (procedure.r#type.to_string())
                        )
                    </div>
                    <p class="text-muted-foreground">
                        "Update the shared details and citations for this propagation procedure."
                    </p>
                </hgroup>
            </section>
            cited_object_layout(
                cited_object_main_content(
                    card_header(card_title("Procedure details"))
                    card_content(
                        propagation_procedure_form(
                            procedure: Some(&procedure),
                            attrs: attributes! {
                                method="POST"
                                action=(href!(do_modify, propagation_id: procedure.id))
                            },
                            button("Save changes")
                        )
                    )
                )
                cited_object_citation_section(
                    title: "Citations",
                    let citations = procedure.citation_links.get();
                    for citation_link in citations {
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
        </div>
        let citation_ids = procedure
            .citation_links
            .get()
            .iter()
            .map(|link| link.citation_id)
            .collect::<Vec<_>>();
        add_citation_dialog(
            open_sig: add_citation_dialog_open.clone(),
            exclude: citation_ids,
            form_attrs: attributes! {
                method="POST"
                action=(href!(add_citation, propagation_id: procedure.id))
            },
            title: "Add a new citation for this propagation procedure"
        )
        remove_citation_dialog(
            remove_signal: delete_citation_data.clone(),
            form_attrs: attributes! {
                method="POST"
                action=(delete_citation_data
                    .get()
                    .map(
                        |d|
                            href!(
                                remove_citation,
                                propagation_id: procedure.id,
                                citation_id: d.0,
                            ),
                    ))
            },
            remove_citation_dialog_context(
                remove_citation_dialog_context_item(
                    item_term("Propagation Procedure")
                    item_value((format!("{}: {}", procedure.id, procedure.name)))
                )
            )
        )
    })
}

#[page(
    "/admin/propagation/new",
    with(Metadata::new().subtitle("New Propagation Procedure")),
    with(Crumb::new(async |_cx| Ok(("New".to_string(), None))))
)]
pub async fn new(cx: &Cx) -> topcoat::Result<impl View> {
    let _user = require_user_with_permission(cx, PermissionCode::PropagationCreate).await?;
    Ok(view! {
        <hgroup>
            crumbs()
            <h1>"New Propagation Procedure"</h1>
            <p class="text-muted-foreground">
                "Create a reusable procedure with instructions that can be shared across taxa."
            </p>
        </hgroup>
        propagation_procedure_form(
            procedure: None,
            attrs: attributes! { method="POST" action=(href!(do_create)) },
            button("Create")
        )
    })
}

#[memoize(as_ref)]
async fn propagation_procedure(cx: &Cx) -> topcoat::Result<PropagationProcedure> {
    let propagation_id = propagation_id(cx)?;
    Ok(PropagationProcedure::filter_by_id(propagation_id)
        .include(PropagationProcedure::fields().citations())
        .include(PropagationProcedure::fields().citation_links().citation())
        .one()
        .exec(&mut db(cx))
        .await
        .ok_or_not_found()?)
}

#[page(
    "/propagation/{propagation_id}",
    with(Metadata::from_fn(
        async |cx| {
            let proc = propagation_procedure(cx).await?;
            Ok(Metadata::new().subtitle(&proc.name))
        },
    ))
)]
pub async fn details(cx: &Cx) -> topcoat::Result<impl View> {
    let procedure = propagation_procedure(cx).await?;
    // including the Taxa in the PropagationProcedure query is very slow, so fetch them separately
    let taxa = Taxon::filter(
        Taxon::fields().propagation_procedures().any(
            TaxonPropagationProcedure::fields()
                .propagation_id()
                .eq(procedure.id),
        ),
    )
    .include(
        Taxon::fields().propagation_procedures().filter(
            TaxonPropagationProcedure::fields()
                .propagation_id()
                .eq(procedure.id),
        ),
    )
    .exec(&mut db(cx))
    .await?;

    let delete_dialog_open = signal(cx, || false);
    let actions = [
        Action {
            name: "Edit".to_string(),
            permission: Some(PermissionCode::PropagationEdit),
            item_type: ActionItemType::Link,
            attrs: attributes! { href=(href!(modify, propagation_id: procedure.id)) },
        },
        Action {
            name: "Delete".to_string(),
            permission: Some(PermissionCode::PropagationDelete),
            item_type: ActionItemType::Button,
            attrs: attributes! {
                @click=$(|_e: topcoat::runtime::Event| {
                    delete_dialog_open.set(true);
                })
                class="text-destructive"
            },
        },
    ];
    Ok(view! {
        <div class="flex flex-col gap-6">
            <div class="flex">
                <h1>(&procedure.name)</h1>
                <div class="ms-auto">action_menu(actions: actions.as_slice())</div>
            </div>
            <div class="grid gap-6 lg:grid-cols-3">
                <section class="lg:col-span-2">
                    card(
                        card_header(card_title("Procedure details"))
                        card_content(
                            <div class="flex flex-col gap-6">
                                <div>
                                    item_term("Type")
                                    item_value((procedure.r#type.to_string()))
                                </div>
                                <div>
                                    item_term("Notes")
                                    item_value(
                                        (procedure.notes.as_deref().unwrap_or_default())
                                    )
                                </div>
                                <div>
                                    item_term("Instructions")
                                    item_value(
                                        attrs: attributes! { class="text-lg leading-7" },
                                        (&procedure.instructions)
                                    )
                                </div>
                                <div>
                                    item_term("Citations")
                                    item_value(
                                        if !procedure.citations.get().is_empty() {
                                            citation_list(
                                                citations: procedure.citations.get().iter().collect()
                                            )
                                        } else {
                                            "None"
                                        }
                                    )
                                </div>
                            </div>
                        )
                    )
                </section>
                <section>
                    <h3>"Associated Taxa"</h3>
                    <div>
                        if !taxa.is_empty() {
                            <ul>
                                for taxon in taxa {
                                    <li class="flex items-baseline gap-2">
                                        <span class="latin">
                                            <a href=(href!(taxa::details, taxa::taxon_id: taxon.id))>
                                                (&taxon.complete_name)
                                            </a>
                                        </span>
                                    </li>
                                }
                            </ul>
                        } else {
                            "None"
                        }
                    </div>
                </section>
            </div>
        </div>
        alert_dialog(
            open: delete_dialog_open.get(),
            dialog_content(
                dialog_header(
                    dialog_title("Delete this procedure?")
                    dialog_description("This action is not reversible")
                )
                dialog_footer(
                    button(
                        attrs: attributes! {
                            @click=$(|e: topcoat::runtime::Event| {
                                e.prevent_default();
                                delete_dialog_open.set(false)
                            })
                        },
                        "Cancel"
                    )
                    <form
                        action=(href!(delete_propagation, propagation_id: procedure.id))
                        method="POST"
                    >
                        button(
                            variant: ButtonVariant::Destructive,
                            attrs: attributes! {},
                            "Delete"
                        )
                    </form>
                )
            )
        )
    })
}

#[route(POST "/admin/propagation/{propagation_id}/delete")]
pub async fn delete_propagation(cx: &Cx) -> topcoat::Result<SeeOther> {
    let _ = require_user_with_permission(cx, PermissionCode::PropagationDelete).await?;
    let id = *propagation_id(cx)?;
    match PropagationProcedure::delete_by_id(&mut db(cx), id).await {
        Ok(_) => {
            flash::push_message(
                cx,
                FlashMessage::Success(format!("Deleted propagation procedure {id}")),
            )?;
            Ok(see_other(href!(crate::home::index).resolve(cx)))
        }
        Err(e) => {
            flash::push_message(
                cx,
                FlashMessage::Failure(format!("Failed to delete propagation procedure : {e}")),
            )?;
            Err(see_other(href!(details, propagation_id: id).resolve(cx)).into())
        }
    }
}

#[derive(Debug, Deserialize)]
struct AddCitationParams {
    citation_id: u64,
}

#[route(POST "/propagation/{propagation_id}/citations")]
pub async fn add_citation(
    cx: &Cx,
    Form(params): Form<AddCitationParams>,
) -> topcoat::Result<SeeOther> {
    let _ = require_user_with_permission(cx, PermissionCode::PropagationEdit).await?;

    let propagation_id = *propagation_id(cx)?;
    PropagationProcedureCitation::create()
        .propagation_id(propagation_id)
        .citation_id(params.citation_id)
        .exec(&mut db(cx))
        .await?;
    Ok(see_other(
        href!(modify, propagation_id: propagation_id).resolve(cx),
    ))
}

#[route(POST "/propagation/{propagation_id}/citations/{citation_id}/delete")]
pub async fn remove_citation(cx: &Cx) -> topcoat::Result<SeeOther> {
    let _ = require_user_with_permission(cx, PermissionCode::PropagationEdit).await?;
    let propagation_id = *propagation_id(cx)?;
    let citation_id = *citation_id(cx)?;
    PropagationProcedureCitation::delete_by_citation_id_and_propagation_id(
        &mut db(cx),
        citation_id,
        propagation_id,
    )
    .await?;
    Ok(see_other(
        href!(modify, propagation_id: propagation_id).resolve(cx),
    ))
}
