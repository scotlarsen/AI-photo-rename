export type RenameStatus =
  | "Pending"
  | "Completed"
  | { Failed: string }
  | "Undone";

export interface RenameEntry {
  original_path: string;
  new_path: string;
  original_name: string;
  new_name: string;
  status: RenameStatus;
}

export interface RenamePlan {
  entries: RenameEntry[];
  template_pattern: string;
  created_at: string;
  is_copy: boolean;
}
