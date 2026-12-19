pub mod archive;
pub mod browse;
mod compress;
mod extract;
pub mod search;
mod stored_zip;
pub mod uploads;
pub mod util;

use actix_web::{guard, web};

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(
		web::scope("/instances/{id}/files")
			.service(browse::list_dir)
			.service(browse::read_text)
			.service(
				web::resource("/content")
					.guard(guard::Put())
					.app_data(crate::json_config(browse::WRITE_TEXT_BODY_LIMIT))
					.route(web::put().to(browse::write_text)),
			)
			.service(browse::make_dir)
			.service(browse::rename_entry)
			.service(browse::delete_entries)
			.service(search::search_files)
			.service(archive::archive_entries)
			.service(archive::extract_archive)
			.service(archive::download)
			.service(archive::zip_selection)
			.service(uploads::create_upload)
			.service(uploads::upload_status)
			.service(uploads::upload_chunk)
			.service(uploads::finalize_upload)
			.service(uploads::cancel_upload),
	);
}
