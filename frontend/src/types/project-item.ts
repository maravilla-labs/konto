export type ProjectItemType = 'phase' | 'work_package' | 'task';
export type ProjectItemStatus = 'pending' | 'in_progress' | 'completed' | 'cancelled';

export interface ProjectItem {
  id: string;
  project_id: string;
  parent_id?: string;
  item_type: ProjectItemType;
  name: string;
  description?: string;
  status: ProjectItemStatus;
  assignee_id?: string;
  start_date?: string;
  due_date?: string;
  estimated_hours?: number;
  budget_hours?: number;
  budget_amount?: number;
  sort_order: number;
  children?: ProjectItem[];
  created_at: string;
  updated_at: string;
}

export interface CreateProjectItemRequest {
  parent_id?: string | null;
  item_type: ProjectItemType;
  name: string;
  description?: string | null;
  status?: string | null;
  assignee_id?: string | null;
  start_date?: string | null;
  due_date?: string | null;
  estimated_hours?: number | null;
  budget_hours?: number | null;
  budget_amount?: number | null;
  sort_order?: number | null;
}

export interface UpdateProjectItemRequest {
  parent_id?: string | null;
  name?: string | null;
  description?: string | null;
  status?: string | null;
  assignee_id?: string | null;
  start_date?: string | null;
  due_date?: string | null;
  estimated_hours?: number | null;
  budget_hours?: number | null;
  budget_amount?: number | null;
  sort_order?: number | null;
}
